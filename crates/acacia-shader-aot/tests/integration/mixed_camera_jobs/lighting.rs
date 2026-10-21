use super::*;

#[test]
fn a_camera3d_output_does_not_build_the_camera2d_lighting_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for camera2d_first in [false, true] {
        let (mut app, target, camera3d) = bare_mixed_app(&gpu, true);
        look_at_z0_from_z111(&mut app, camera3d);
        spawn_white_sprite(&mut app, &gpu);
        if camera2d_first {
            let camera2d = app.world.spawn();
            app.world.add_component(
                camera2d,
                Camera2D {
                    priority: -1,
                    clear_mode: CameraClearMode::SolidColor as u8,
                    ..Default::default()
                },
            );
            app.world
                .add_component(camera2d, GlobalTransform2D::default());
        }
        let pixels = render(&mut app, &target, &gpu);
        app.world
            .resource::<acacia_render::RenderGraph>()
            .compile()
            .expect("an output without 2D lighting must have no orphaned light resources");
        assert!(
            Pixel::ToneMappedWhite.matches(pixel(&pixels, 32)),
            "the Camera3D still sees its world sprite: {:?}, prior 2D {camera2d_first}",
            pixel(&pixels, 32)
        );
        let graph = app.world.resource::<acacia_render::RenderGraph>();
        assert!(
            !graph.has_resource("sprite_color") && !graph.has_resource("sprite_normal"),
            "unused 2D light attachments remain in a Camera3D output; 2D first: {camera2d_first}"
        );
    }
}
