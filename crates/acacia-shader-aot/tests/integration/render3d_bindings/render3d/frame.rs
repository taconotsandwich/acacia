use super::*;

pub fn camera_clear_reaches_the_frame_target(fixture: &Fixture) {
    use acacia_app::{App, DefaultPlugins, FrameExecution};
    use acacia_ecs::GlobalTransform3D;
    use acacia_render::{camera::CameraClearMode, FrameTargetDescriptor};
    use acacia_render3d::Camera3D;
    use acacia_shader::ShaderVariantCache;

    let gpu = &fixture.gpu;
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(Arc::clone(&fixture.shaders)));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.add_plugin(acacia_material::PbrPlugin);
    app.add_plugin(acacia_line::LinePlugin);
    app.world
        .resource::<acacia_render::RenderPipeline>()
        .validate()
        .unwrap();
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    let target = FrameTargetDescriptor::game_view(321, 241)
        .with_debug_readback()
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera3D::default());
    app.world
        .add_component(camera, GlobalTransform3D::default());
    for channel in [0, 1] {
        let camera = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        camera.clear_mode = CameraClearMode::SolidColor;
        camera.clear_color = [0.0, 0.0, 0.0, 1.0];
        camera.clear_color[channel] = 1.0;
        app.run_frame(FrameExecution::UpdateAndRender);
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(target.texture).unwrap(),
            target.width,
            target.height,
        ));
        assert!(
            pixels.as_chunks::<4>().0.iter().all(|pixel| {
                pixel[3] == 255
                    && pixel[channel] >= 96
                    && (0..3).all(|other| {
                        other == channel
                            || u16::from(pixel[channel]) >= u16::from(pixel[other]) + 64
                    })
            }),
            "camera clear did not reach the frame target: {:?}",
            &pixels[..4]
        );
    }
}
