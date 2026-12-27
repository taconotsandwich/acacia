//! Stencil-enabled sprite pipeline bundles for `Camera2D` passes that carry
//! active [`crate::SpriteMask`] or masked draws.

use acacia_gpu::GpuDevice;
use acacia_gpu::api::RenderPipeline;
use acacia_shader::{PipelineBatch, ShaderError, ShaderLibrary};

use crate::pipeline::{
    SPRITE_STENCIL_FORMAT, SpritePipelineDescriptor, SpriteTargetSpace, compile_sprite_bindless_shader,
    compile_sprite_shader, create_sprite_fill_pipeline_with_depth_stencil, create_sprite_mask_pipeline,
    create_sprite_pipeline_with_depth_stencil, sprite_stencil_depth_state,
};
#[cfg(feature = "lighting-2d")]
use crate::pipeline::{compile_sprite_lit_bindless_shader, compile_sprite_lit_shader};
use crate::sprite_asset::SpriteAlphaEncoding;
use crate::sprite_mask::{MaskStencilOp, SpriteMaskInteraction};

use super::{SpritePipelineLayouts, SpritePipelines};

/// Sprite pipelines for one `Camera2D` target with the `SPRITE_STENCIL_FORMAT`
/// depth-stencil attachment active: unmasked sprites (`CompareFunction::Always`),
/// masked sprites (`VisibleInsideMask` / `VisibleOutsideMask`), and mask writes
/// (`IncrementClamp` / `DecrementClamp`).
#[derive(Clone)]
pub(crate) struct SpriteStencilPipelines {
    pub(crate) unmasked: SpritePipelines,
    inside_premul: RenderPipeline,
    inside_straight: RenderPipeline,
    outside_premul: RenderPipeline,
    outside_straight: RenderPipeline,
    mask_inc: RenderPipeline,
    mask_dec: RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    inside_premul_lit: RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    inside_straight_lit: RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    outside_premul_lit: RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    outside_straight_lit: RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    mask_inc_lit: RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    mask_dec_lit: RenderPipeline,
}

impl SpriteStencilPipelines {
    pub(super) fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        layouts: SpritePipelineLayouts<'_>,
        color_format: acacia_rhi::TextureFormat,
        sample_count: u32,
        space: SpriteTargetSpace,
    ) -> Result<Self, ShaderError> {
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

        let make_sprite = |shader: &acacia_gpu::api::ShaderModule,
                           atlas_bgl: &acacia_gpu::api::BindGroupLayout,
                           normal: Option<&acacia_gpu::api::BindGroupLayout>,
                           alpha_mode: SpriteAlphaEncoding,
                           lit: bool,
                           interaction: SpriteMaskInteraction| {
            create_sprite_pipeline_with_depth_stencil(
                gpu,
                shader,
                layouts.view,
                atlas_bgl,
                normal,
                None,
                SpritePipelineDescriptor {
                    motion_layout: None,
                    color_format,
                    sample_count,
                    depth_format: None,
                    alpha_mode,
                    lit,
                },
                sprite_stencil_depth_state(Some(SPRITE_STENCIL_FORMAT), interaction),
            )
            .map_err(ShaderError::from)
        };
        let make_mask = |shader: &acacia_gpu::api::ShaderModule, lit: bool, op: MaskStencilOp| {
            create_sprite_mask_pipeline(
                gpu,
                shader,
                layouts.view,
                layouts.atlas,
                color_format,
                sample_count,
                SPRITE_STENCIL_FORMAT,
                lit,
                op,
            )
            .map_err(ShaderError::from)
        };
        let none_ds = sprite_stencil_depth_state(Some(SPRITE_STENCIL_FORMAT), SpriteMaskInteraction::None);

        let mut batch = PipelineBatch::default();
        let premul = batch.take(make_sprite(
            &shader_premul,
            layouts.atlas,
            None,
            SpriteAlphaEncoding::Premultiplied,
            false,
            SpriteMaskInteraction::None,
        ));
        let straight = batch.take(make_sprite(
            &shader_straight,
            layouts.atlas,
            None,
            SpriteAlphaEncoding::Straight,
            false,
            SpriteMaskInteraction::None,
        ));
        let bindless = if let (Some(sh), Some(bgl)) = (shader_bindless.as_ref(), layouts.bindless_atlas) {
            batch.take(make_sprite(
                sh,
                bgl,
                None,
                SpriteAlphaEncoding::Premultiplied,
                false,
                SpriteMaskInteraction::None,
            ))
        } else {
            None
        };
        let fill = batch.take(
            create_sprite_fill_pipeline_with_depth_stencil(
                gpu,
                &shader_premul,
                color_format,
                sample_count,
                none_ds,
                false,
            )
            .map_err(ShaderError::from),
        );
        let inside_premul = batch.take(make_sprite(
            &shader_premul,
            layouts.atlas,
            None,
            SpriteAlphaEncoding::Premultiplied,
            false,
            SpriteMaskInteraction::VisibleInsideMask,
        ));
        let inside_straight = batch.take(make_sprite(
            &shader_straight,
            layouts.atlas,
            None,
            SpriteAlphaEncoding::Straight,
            false,
            SpriteMaskInteraction::VisibleInsideMask,
        ));
        let outside_premul = batch.take(make_sprite(
            &shader_premul,
            layouts.atlas,
            None,
            SpriteAlphaEncoding::Premultiplied,
            false,
            SpriteMaskInteraction::VisibleOutsideMask,
        ));
        let outside_straight = batch.take(make_sprite(
            &shader_straight,
            layouts.atlas,
            None,
            SpriteAlphaEncoding::Straight,
            false,
            SpriteMaskInteraction::VisibleOutsideMask,
        ));
        let mask_inc = batch.take(make_mask(&shader_straight, false, MaskStencilOp::Increment));
        let mask_dec = batch.take(make_mask(&shader_straight, false, MaskStencilOp::Decrement));

        #[cfg(feature = "lighting-2d")]
        let premul_lit = batch.take(make_sprite(
            &shader_premul_lit,
            layouts.atlas,
            Some(layouts.normal),
            SpriteAlphaEncoding::Premultiplied,
            true,
            SpriteMaskInteraction::None,
        ));
        #[cfg(feature = "lighting-2d")]
        let straight_lit = batch.take(make_sprite(
            &shader_straight_lit,
            layouts.atlas,
            Some(layouts.normal),
            SpriteAlphaEncoding::Straight,
            true,
            SpriteMaskInteraction::None,
        ));
        #[cfg(feature = "lighting-2d")]
        let bindless_lit = if let (Some(sh), Some(atlas_bgl), Some(normal_bgl)) = (
            shader_bindless_lit.as_ref(),
            layouts.bindless_atlas,
            layouts.bindless_normal,
        ) {
            batch.take(make_sprite(
                sh,
                atlas_bgl,
                Some(normal_bgl),
                SpriteAlphaEncoding::Premultiplied,
                true,
                SpriteMaskInteraction::None,
            ))
        } else {
            None
        };
        #[cfg(feature = "lighting-2d")]
        let fill_lit = batch.take(
            create_sprite_fill_pipeline_with_depth_stencil(
                gpu,
                &shader_premul_lit,
                color_format,
                sample_count,
                none_ds,
                true,
            )
            .map_err(ShaderError::from),
        );
        #[cfg(feature = "lighting-2d")]
        let inside_premul_lit = batch.take(make_sprite(
            &shader_premul_lit,
            layouts.atlas,
            Some(layouts.normal),
            SpriteAlphaEncoding::Premultiplied,
            true,
            SpriteMaskInteraction::VisibleInsideMask,
        ));
        #[cfg(feature = "lighting-2d")]
        let inside_straight_lit = batch.take(make_sprite(
            &shader_straight_lit,
            layouts.atlas,
            Some(layouts.normal),
            SpriteAlphaEncoding::Straight,
            true,
            SpriteMaskInteraction::VisibleInsideMask,
        ));
        #[cfg(feature = "lighting-2d")]
        let outside_premul_lit = batch.take(make_sprite(
            &shader_premul_lit,
            layouts.atlas,
            Some(layouts.normal),
            SpriteAlphaEncoding::Premultiplied,
            true,
            SpriteMaskInteraction::VisibleOutsideMask,
        ));
        #[cfg(feature = "lighting-2d")]
        let outside_straight_lit = batch.take(make_sprite(
            &shader_straight_lit,
            layouts.atlas,
            Some(layouts.normal),
            SpriteAlphaEncoding::Straight,
            true,
            SpriteMaskInteraction::VisibleOutsideMask,
        ));
        #[cfg(feature = "lighting-2d")]
        let mask_inc_lit = batch.take(make_mask(&shader_straight_lit, true, MaskStencilOp::Increment));
        #[cfg(feature = "lighting-2d")]
        let mask_dec_lit = batch.take(make_mask(&shader_straight_lit, true, MaskStencilOp::Decrement));

        batch.finish()?;

        let unmasked = SpritePipelines {
            premul: premul.expect("stencil premul pipeline"),
            straight: straight.expect("stencil straight pipeline"),
            bindless,
            #[cfg(feature = "lighting-2d")]
            premul_lit: premul_lit.expect("stencil premul lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            straight_lit: straight_lit.expect("stencil straight lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            bindless_lit,
            fill: fill.expect("stencil fill pipeline"),
            #[cfg(feature = "lighting-2d")]
            fill_lit: fill_lit.expect("stencil fill lit pipeline"),
        };

        Ok(Self {
            unmasked,
            inside_premul: inside_premul.expect("inside premul pipeline"),
            inside_straight: inside_straight.expect("inside straight pipeline"),
            outside_premul: outside_premul.expect("outside premul pipeline"),
            outside_straight: outside_straight.expect("outside straight pipeline"),
            mask_inc: mask_inc.expect("mask inc pipeline"),
            mask_dec: mask_dec.expect("mask dec pipeline"),
            #[cfg(feature = "lighting-2d")]
            inside_premul_lit: inside_premul_lit.expect("inside premul lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            inside_straight_lit: inside_straight_lit.expect("inside straight lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            outside_premul_lit: outside_premul_lit.expect("outside premul lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            outside_straight_lit: outside_straight_lit.expect("outside straight lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            mask_inc_lit: mask_inc_lit.expect("mask inc lit pipeline"),
            #[cfg(feature = "lighting-2d")]
            mask_dec_lit: mask_dec_lit.expect("mask dec lit pipeline"),
        })
    }

    /// Pick the masked sprite pipeline matching `interaction`, `alpha_mode`,
    /// and `lit`.
    pub(crate) fn sprite_for(
        &self,
        interaction: SpriteMaskInteraction,
        alpha_mode: SpriteAlphaEncoding,
        lit: bool,
    ) -> &RenderPipeline {
        match interaction {
            SpriteMaskInteraction::None => self.unmasked.sprite(alpha_mode, lit),
            SpriteMaskInteraction::VisibleInsideMask => {
                #[cfg(feature = "lighting-2d")]
                if lit {
                    return match alpha_mode {
                        SpriteAlphaEncoding::Premultiplied => &self.inside_premul_lit,
                        SpriteAlphaEncoding::Straight => &self.inside_straight_lit,
                    };
                }
                #[cfg(not(feature = "lighting-2d"))]
                assert!(!lit, "lit sprite pipeline requires the acacia-light2d package");
                match alpha_mode {
                    SpriteAlphaEncoding::Premultiplied => &self.inside_premul,
                    SpriteAlphaEncoding::Straight => &self.inside_straight,
                }
            }
            SpriteMaskInteraction::VisibleOutsideMask => {
                #[cfg(feature = "lighting-2d")]
                if lit {
                    return match alpha_mode {
                        SpriteAlphaEncoding::Premultiplied => &self.outside_premul_lit,
                        SpriteAlphaEncoding::Straight => &self.outside_straight_lit,
                    };
                }
                #[cfg(not(feature = "lighting-2d"))]
                assert!(!lit, "lit sprite pipeline requires the acacia-light2d package");
                match alpha_mode {
                    SpriteAlphaEncoding::Premultiplied => &self.outside_premul,
                    SpriteAlphaEncoding::Straight => &self.outside_straight,
                }
            }
        }
    }

    /// Pick the stencil mask write pipeline (`Increment` or `Decrement`).
    pub(crate) fn mask(&self, op: MaskStencilOp, lit: bool) -> &RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return match op {
                MaskStencilOp::Increment => &self.mask_inc_lit,
                MaskStencilOp::Decrement => &self.mask_dec_lit,
            };
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(!lit, "lit sprite pipeline requires the acacia-light2d package");
        match op {
            MaskStencilOp::Increment => &self.mask_inc,
            MaskStencilOp::Decrement => &self.mask_dec,
        }
    }
}
