use super::*;

pub fn camera_clear_reaches_the_frame_target(fixture: &Fixture) {
    use acacia_app::{App, DefaultPlugins, FrameExecution};
    use acacia_ecs::WorldTransform3D;
    use acacia_render::{FrameTargetDescriptor, camera::CameraClearMode};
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
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world
        .resource::<acacia_render::AcaciaRenderer>()
        .validate()
        .unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let target = FrameTargetDescriptor::game_view(321, 241)
        .with_debug_readback()
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera3D::default());
    app.world.add_component(camera, WorldTransform3D::default());
    // Daylight, the default, and a lit interior: the clear colour is
    // display-referred, so the camera's exposure must leave it as it is.
    let exposures = [15.0, 3.0];
    for channel in [0, 1] {
        let frames = exposures.map(|ev100| {
            let mut camera = app.world.get_component_mut::<Camera3D>(camera).unwrap();
            camera.set_clear_mode(CameraClearMode::SolidColor);
            let clear_color = [acacia_core::Color::RED, acacia_core::Color::GREEN][channel];
            camera.set_clear_color(clear_color);
            let mut exposure = camera.exposure();
            exposure.ev100 = ev100;
            camera.set_exposure(exposure).unwrap();
            app.run_frame(FrameExecution::UpdateAndRender);
            let textures = app.world.resource::<TextureStore>();
            pollster::block_on(acacia_gpu::read_texture_rgba8(
                gpu,
                textures.texture(target.texture).unwrap(),
                target.width,
                target.height,
            ))
        });
        for (ev100, pixels) in exposures.iter().zip(&frames) {
            assert!(
                pixels.as_chunks::<4>().0.iter().all(|pixel| {
                    pixel[3] == 255
                        && pixel[channel] >= 96
                        && (0..3)
                            .all(|other| other == channel || u16::from(pixel[channel]) >= u16::from(pixel[other]) + 64)
                }),
                "camera clear did not reach the frame target at EV100 {ev100}: {:?}",
                &pixels[..4]
            );
        }
        assert!(
            frames[0] == frames[1],
            "the camera clear changed with the exposure: {:?} at EV100 {}, {:?} at EV100 {}",
            &frames[0][..4],
            exposures[0],
            &frames[1][..4],
            exposures[1]
        );
    }
}
