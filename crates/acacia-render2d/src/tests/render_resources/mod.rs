use super::*;
use crate::render_feature::RenderFeature2D;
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
        hdr_format: acacia_gpu::api::TextureFormat::Rgba16Float,
        ldr_format: acacia_gpu::api::TextureFormat::Bgra8UnormSrgb,
        ..RenderTargetSettings::default()
    };
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(RenderFeature2D::with_target(SPRITE_COLOR_TARGET)));
    world.insert_resource(pipeline);

    assert_eq!(
        sprite_target_format(&world, &settings),
        acacia_gpu::api::TextureFormat::Rgba16Float
    );
}
