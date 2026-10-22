use super::*;

#[test]
fn sprite_preparation_follows_the_layer_that_draws_the_current_output() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _, _) = world_space_app(&gpu, 1, unlit_blue(), NO_EXTRA);
    for enabled in [false, true, false] {
        app.world
            .resource_mut::<RenderPipeline>()
            .set_feature_enabled(acacia_render2d::WORLD_SPRITES_FEATURE_ID, enabled);
        let pixels = render(&mut app, &target, &gpu);
        let want = if enabled {
            Pixel::ToneMappedWhite
        } else {
            Pixel::Reddish
        };
        assert!(
            want.matches(pixel(&pixels, 40)),
            "world sprites enabled {enabled}: {:?}",
            pixel(&pixels, 40)
        );
        let count = app
            .world
            .get_resource::<acacia_render2d::SpritePreparedFrame>()
            .map_or(0, |frame| frame.frame_sprites);
        assert_eq!(
            count,
            usize::from(enabled),
            "prepare sprites only when a layer draws the current output; enabled {enabled}"
        );
    }
}

#[test]
fn an_all_view_sprite_layer_still_prepares_sprites_in_a_camera3d_output() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _, _) = world_space_app(&gpu, 1, unlit_blue(), NO_EXTRA);
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    pipeline.set_feature_enabled(acacia_render2d::WORLD_SPRITES_FEATURE_ID, false);
    let index = pipeline
        .feature_index(acacia_render2d::RENDER2D_FEATURE_ID)
        .unwrap();
    pipeline.remove_feature(acacia_render2d::RENDER2D_FEATURE_ID);
    pipeline.insert_feature(
        index,
        Box::new(acacia_render2d::RenderFeature2D::with_target("ldr")),
    );
    let pixels = render(&mut app, &target, &gpu);
    assert!(
        WHITE.matches(pixel(&pixels, 40)),
        "the all-view layer must draw its sprite: {:?}",
        pixel(&pixels, 40)
    );
    assert_eq!(
        app.world
            .resource::<acacia_render2d::SpritePreparedFrame>()
            .frame_sprites,
        1
    );
}
