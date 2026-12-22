use acacia_ecs::World;

use crate::render_feature::feature::AcaciaSpritesFeature;

use super::pipelines::{SpritePipelineBundle, SpritePipelineVariant, build_sprite_pipeline_bundle};
use super::*;

#[test]
fn lazy_init_no_op_without_gpu() {
    let mut world = World::new();
    prepare_sprite_render_resources_system(&mut world);
    assert!(world.get_resource::<SpriteRenderResources>().is_none());
}

#[test]
fn sprite_color_target_uses_hdr_format() {
    let mut world = World::new();
    let settings = RenderTargetSettings {
        hdr_format: acacia_rhi::TextureFormat::Rgba16Float,
        ldr_format: acacia_rhi::TextureFormat::Bgra8UnormSrgb,
        ..RenderTargetSettings::default()
    };
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(AcaciaSpritesFeature::with_target(SPRITE_COLOR_TARGET)));
    world.insert_resource(pipeline);

    assert_eq!(
        sprite_target_format(&world, &settings),
        acacia_rhi::TextureFormat::Rgba16Float
    );
}

#[test]
fn lazy_initialization_queries_the_sprite_target_only_during_rendering() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use acacia_ecs::FrameExecution;
    use acacia_render::AcaciaRenderFeature;

    struct ObservedSpriteTarget(Arc<AtomicBool>);

    impl AcaciaRenderFeature for ObservedSpriteTarget {
        fn id(&self) -> &'static str {
            "acacia::sprites"
        }

        fn name(&self) -> &str {
            "Observed sprite target"
        }

        fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
    }

    impl acacia_render::engine::NativeRenderFeature for ObservedSpriteTarget {
        fn produces(&self) -> Vec<PipelineSlot> {
            self.0.store(true, Ordering::Relaxed);
            vec![PipelineSlot::Color("hdr".to_owned())]
        }
    }

    let queried = Arc::new(AtomicBool::new(false));
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(ObservedSpriteTarget(Arc::clone(&queried))));
    let mut app = App::new();
    app.world.insert_resource(pipeline);
    app.world.insert_resource(RenderTargetSettings::default());
    register_lazy_init_system(&mut app);
    queried.store(false, Ordering::Relaxed);

    app.run_frame(FrameExecution::UpdateOnly);
    assert!(!queried.load(Ordering::Relaxed));

    app.run_frame(FrameExecution::RenderOnly);
    assert!(queried.load(Ordering::Relaxed));
    assert!(app.world.get_resource::<SpriteRenderResources>().is_none());
}

fn expected_variants(include_bindless: bool) -> Vec<SpritePipelineVariant> {
    let mut variants = vec![SpritePipelineVariant::Premul, SpritePipelineVariant::Straight];
    if include_bindless {
        variants.push(SpritePipelineVariant::Bindless);
    }
    #[cfg(feature = "lighting-2d")]
    {
        variants.push(SpritePipelineVariant::PremulLit);
        variants.push(SpritePipelineVariant::StraightLit);
        if include_bindless {
            variants.push(SpritePipelineVariant::BindlessLit);
        }
    }
    variants.push(SpritePipelineVariant::Fill);
    #[cfg(feature = "lighting-2d")]
    variants.push(SpritePipelineVariant::FillLit);
    variants
}

fn build_variants(
    include_bindless: bool,
    build: impl FnMut(SpritePipelineVariant) -> Result<u32, ShaderError>,
) -> Result<SpritePipelineBundle<u32>, ShaderError> {
    build_sprite_pipeline_bundle(
        include_bindless,
        #[cfg(feature = "lighting-2d")]
        include_bindless,
        build,
    )
}

#[test]
fn a_sprite_target_queues_every_variant_and_is_ready_only_with_all_of_them() {
    for ready in [vec![], vec![SpritePipelineVariant::Premul, SpritePipelineVariant::Fill]] {
        let mut queued = Vec::new();
        let pending = build_variants(true, |variant| {
            queued.push(variant);
            if ready.contains(&variant) {
                Ok(1)
            } else {
                Err(GpuError::PipelineNotReady.into())
            }
        });
        assert!(pending.is_err_and(|error| error.is_pipeline_not_ready()));
        assert_eq!(queued, expected_variants(true));
    }

    let bundle = build_variants(true, |variant| Ok(variant as u32 + 1)).expect("every variant is ready");
    assert_eq!(bundle.premul, SpritePipelineVariant::Premul as u32 + 1);
    assert_eq!(bundle.straight, SpritePipelineVariant::Straight as u32 + 1);
    assert_eq!(bundle.bindless, Some(SpritePipelineVariant::Bindless as u32 + 1));
    assert_eq!(bundle.fill, SpritePipelineVariant::Fill as u32 + 1);
}

#[test]
fn a_sprite_variant_that_fails_fails_its_target_while_others_compile() {
    let mut queued = Vec::new();
    let failed = build_variants(false, |variant| {
        queued.push(variant);
        Err(if variant == SpritePipelineVariant::Straight {
            GpuError::ShaderCompilation("incompatible sample count".into()).into()
        } else {
            GpuError::PipelineNotReady.into()
        })
    });
    assert_eq!(queued, expected_variants(false));
    assert_eq!(
        failed.unwrap_err().to_string(),
        "shader compilation failed: incompatible sample count"
    );
}
