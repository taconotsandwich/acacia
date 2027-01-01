use super::*;

#[test]
fn ui_draws_into_a_camera2ds_texture_of_another_format_than_the_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for in_world in [true, false] {
        let (mut app, _, camera3d) = ui_app(&gpu, true);
        let window = acacia_render::FrameTargetDescriptor::new(
            acacia_render::FrameTargetKind::Swapchain,
            "ui_bgra_frame",
            64,
            64,
            acacia_rhi::TextureFormat::Bgra8UnormSrgb,
        )
        .with_debug_readback()
        .create(&gpu, &mut app.world.resource_mut::<acacia_gpu::TextureStore>());
        app.add_resource(window.clone());
        app.world
            .get_component_mut::<Camera3D>(camera3d)
            .unwrap()
            .set_culling_mask(acacia_app::RenderLayerMask::new(0));
        let mut textures = acacia_gpu::RuntimeRenderTextureRegistry::new();
        let target = textures
            .create_with_gpu(
                64,
                64,
                acacia_gpu::TextureFormat::Rgba8UnormSrgb,
                &gpu,
                &mut app.world.resource_mut::<acacia_gpu::TextureStore>(),
            )
            .unwrap();
        app.add_resource(textures);
        let camera2d = app.world.spawn();
        app.world.add_component(
            camera2d,
            Camera2D::default()
                .with_priority(1)
                .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                    acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target.value()),
                ))
                .unwrap()
                .with_clear_mode(CameraClearMode::SolidColor)
                .with_background_color(TEAL),
        );
        app.world.add_component(camera2d, WorldTransform2D::default());
        if in_world {
            let node = app.world.spawn();
            app.world.add_component(node, WorldTransform2D::default());
            show(&mut app, Canvas::World(node), [16.0; 2], [0.0; 2], [16.0; 2]);
        } else {
            show(
                &mut app,
                Canvas::Camera(camera2d, [0, 0, 64, 64]),
                [64.0; 2],
                [24.0; 2],
                [16.0; 2],
            );
        }
        render(&mut app, &window, &gpu);
        let handle = acacia_gpu::engine::RuntimeRenderTextureState::of(
            app.world
                .resource::<acacia_gpu::RuntimeRenderTextureRegistry>()
                .get(target)
                .unwrap(),
        )
        .color_texture
        .unwrap();
        let textures = app.world.resource::<acacia_gpu::TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(handle).unwrap(),
            64,
            64,
        ));
        let got = pixel(&pixels, 32);
        assert!(
            Pixel::Greenish.matches(got),
            "world canvas {in_world}: got {got:?}, want green UI in the RGBA camera texture"
        );
        let got = pixel(&pixels, 16);
        assert!(
            TEAL_PIXEL.matches(got),
            "world canvas {in_world}: got {got:?}, want the camera background outside UI"
        );
    }
}

#[test]
fn ui_follows_the_output_when_the_frame_target_changes_format() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, _, _) = ui_app(&gpu, true);
    show(&mut app, Canvas::Overlay, [64.0; 2], [24.0; 2], [16.0; 2]);
    for format in [
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        acacia_rhi::TextureFormat::Bgra8UnormSrgb,
    ] {
        let target = acacia_render::FrameTargetDescriptor::new(
            acacia_render::FrameTargetKind::Swapchain,
            "ui_frame_format",
            64,
            64,
            format,
        )
        .with_debug_readback()
        .create(&gpu, &mut app.world.resource_mut::<acacia_gpu::TextureStore>());
        app.add_resource(target.clone());
        let pixels = render(&mut app, &target, &gpu);
        let got = pixel(&pixels, 32);
        assert!(
            Pixel::Greenish.matches(got),
            "output {format:?}: got {got:?}, want green UI"
        );
    }
}
