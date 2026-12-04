use super::*;
use crate::render_feature::SpritesFeature;
use acacia_ecs::World;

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
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(SpritesFeature::with_target(SPRITE_COLOR_TARGET)));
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
    use acacia_render::{RenderFeature, RenderGraph};

    struct ObservedSpriteTarget(Arc<AtomicBool>);

    impl RenderFeature for ObservedSpriteTarget {
        fn id(&self) -> &'static str {
            "acacia::sprites"
        }

        fn name(&self) -> &str {
            "Observed sprite target"
        }

        fn produces(&self) -> Vec<PipelineSlot> {
            self.0.store(true, Ordering::Relaxed);
            vec![PipelineSlot::Color("hdr".to_owned())]
        }

        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    }

    let queried = Arc::new(AtomicBool::new(false));
    let mut pipeline = RenderPipeline::new();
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
