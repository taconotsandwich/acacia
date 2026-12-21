use acacia_ecs::World;

use crate::render_feature::feature::AcaciaSpritesFeature;

use super::pipelines::{
    CachedTargetPipelines, SpritePipelineBundle, SpritePipelineVariant, build_sprite_pipeline_bundle,
    resolve_cached_target,
};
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

#[test]
fn sprite_pipeline_target_queues_all_variants_and_publishes_when_ready() {
    let target: SpritePipelineTarget = (
        acacia_rhi::TextureFormat::Rgba16Float,
        Some(acacia_rhi::TextureFormat::Depth32Float),
        4,
        SpriteTargetSpace::SceneReferred,
    );
    let mut cache: HashMap<SpritePipelineTarget, CachedTargetPipelines<SpritePipelineBundle<u32>>> = HashMap::new();
    let mut error_count = 0usize;
    let mut ready_variants: Vec<SpritePipelineVariant> = Vec::new();

    // First demand: every variant is pending, and every variant is queued in one pass.
    let mut queued = Vec::new();
    let first = resolve_cached_target(
        &mut cache,
        target,
        || {
            build_sprite_pipeline_bundle(
                true,
                #[cfg(feature = "lighting-2d")]
                true,
                |variant| {
                    queued.push(variant);
                    if ready_variants.contains(&variant) {
                        Ok(queued.len() as u32)
                    } else {
                        Err(ShaderError::Gpu(GpuError::PipelineNotReady))
                    }
                },
            )
        },
        |_| error_count += 1,
    );
    assert!(first.is_none());
    assert_eq!(queued, expected_variants(true));
    assert_eq!(error_count, 0);
    assert_eq!(cache.get(&target), Some(&CachedTargetPipelines::Pending));

    // Partial readiness keeps the target pending without publishing or logging errors.
    ready_variants.push(SpritePipelineVariant::Premul);
    ready_variants.push(SpritePipelineVariant::Fill);
    let mut second_queued = Vec::new();
    let second = resolve_cached_target(
        &mut cache,
        target,
        || {
            build_sprite_pipeline_bundle(
                true,
                #[cfg(feature = "lighting-2d")]
                true,
                |variant| {
                    second_queued.push(variant);
                    if ready_variants.contains(&variant) {
                        Ok(10)
                    } else {
                        Err(ShaderError::Gpu(GpuError::PipelineNotReady))
                    }
                },
            )
        },
        |_| error_count += 1,
    );
    assert!(second.is_none());
    assert_eq!(second_queued, expected_variants(true));
    assert_eq!(error_count, 0);
    assert_eq!(cache.get(&target), Some(&CachedTargetPipelines::Pending));

    // Once every variant finishes, the bundle publishes and subsequent lookups hit cache.
    ready_variants = expected_variants(true);
    let third = resolve_cached_target(
        &mut cache,
        target,
        || {
            build_sprite_pipeline_bundle(
                true,
                #[cfg(feature = "lighting-2d")]
                true,
                |variant| {
                    if ready_variants.contains(&variant) {
                        Ok(variant as u32 + 1)
                    } else {
                        Err(ShaderError::Gpu(GpuError::PipelineNotReady))
                    }
                },
            )
        },
        |_| error_count += 1,
    );
    let bundle = third.expect("bundle publishes once all variants are ready");
    assert_eq!(bundle.premul, SpritePipelineVariant::Premul as u32 + 1);
    assert_eq!(bundle.straight, SpritePipelineVariant::Straight as u32 + 1);
    assert_eq!(bundle.bindless, Some(SpritePipelineVariant::Bindless as u32 + 1));
    assert_eq!(bundle.fill, SpritePipelineVariant::Fill as u32 + 1);
    assert_eq!(error_count, 0);

    let mut rebuilt = false;
    let fourth = resolve_cached_target(
        &mut cache,
        target,
        || {
            rebuilt = true;
            Err(ShaderError::Gpu(GpuError::PipelineNotReady))
        },
        |_| error_count += 1,
    );
    assert!(!rebuilt, "ready bundle must be served from cache");
    assert_eq!(fourth, Some(bundle));
    assert_eq!(error_count, 0);
}

#[test]
fn sprite_pipeline_target_pending_to_failed_reports_real_error_once() {
    let target: SpritePipelineTarget = (
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        None,
        4,
        SpriteTargetSpace::Display,
    );
    let mut cache: HashMap<SpritePipelineTarget, CachedTargetPipelines<SpritePipelineBundle<u32>>> = HashMap::new();
    let mut shader_errors: Vec<String> = Vec::new();
    let record = |shader_errors: &mut Vec<String>, error: &ShaderError| match error {
        ShaderError::Gpu(GpuError::ShaderCompilation(message)) => shader_errors.push(message.clone()),
        other => panic!("expected ShaderCompilation, got {other:?}"),
    };

    // First demand is pending and logs nothing.
    let first = resolve_cached_target(
        &mut cache,
        target,
        || {
            build_sprite_pipeline_bundle(
                false,
                #[cfg(feature = "lighting-2d")]
                false,
                |_| Err(ShaderError::Gpu(GpuError::PipelineNotReady)),
            )
        },
        |error| record(&mut shader_errors, error),
    );
    assert!(first.is_none());
    assert!(shader_errors.is_empty());
    assert_eq!(cache.get(&target), Some(&CachedTargetPipelines::Pending));

    // A terminal error alongside pending variants fails the target and logs the real error.
    let mut probed = Vec::new();
    let second = resolve_cached_target(
        &mut cache,
        target,
        || {
            build_sprite_pipeline_bundle(
                false,
                #[cfg(feature = "lighting-2d")]
                false,
                |variant| {
                    probed.push(variant);
                    if variant == SpritePipelineVariant::Straight {
                        Err(ShaderError::Gpu(GpuError::ShaderCompilation(
                            "incompatible sample count".into(),
                        )))
                    } else {
                        Err(ShaderError::Gpu(GpuError::PipelineNotReady))
                    }
                },
            )
        },
        |error| record(&mut shader_errors, error),
    );
    assert!(second.is_none());
    assert_eq!(probed, expected_variants(false));
    assert_eq!(shader_errors, vec!["incompatible sample count"]);
    assert_eq!(cache.get(&target), Some(&CachedTargetPipelines::Failed));

    // Cached terminal failure stays silent and does not re-probe.
    let mut rebuilt = false;
    let third = resolve_cached_target(
        &mut cache,
        target,
        || {
            rebuilt = true;
            build_sprite_pipeline_bundle(
                false,
                #[cfg(feature = "lighting-2d")]
                false,
                |_| Ok(1),
            )
        },
        |error| record(&mut shader_errors, error),
    );
    assert!(third.is_none());
    assert!(!rebuilt, "terminal failure must stay cached");
    assert_eq!(shader_errors.len(), 1);
}
