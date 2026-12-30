//! The sun's light on the ground, which the renderer uploads, against the
//! light the sky scatters from the same component.

use acacia_app::App;
use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, GpuDevice};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_material::{GpuLight3D, LightBuffer3D, prepare_lights};
use glam::Vec3;

use super::sky_view::{spawn_light, sun, towards};
use crate::atmosphere_luts::atmosphere_lights;

const INTENSITY: f32 = 1000.0;

/// The light the renderer shades the ground with, from the world's one
/// directional light: its color times its intensity, as uploaded.
fn ground_light(world: &mut World, gpu: &GpuDevice) -> Vec3 {
    let mut buffers = BufferStore::new();
    let lights = LightBuffer3D::new(gpu, &mut buffers, &mut BindGroupStore::new());
    let buffer = lights.buffer;
    world.insert_resource(buffers);
    world.insert_resource(lights);
    world.insert_resource(FrameUploadBatch::new());
    let mut system = prepare_lights.into_system();
    system.initialize(world);
    system.run(world);
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    uploads.submit(gpu).expect("the lights upload");
    assert_eq!(world.resource::<LightBuffer3D>().count, 1);
    let buffers = world.resource::<BufferStore>();
    let end = 16 + std::mem::size_of::<GpuLight3D>() as u64;
    let bytes = pollster::block_on(gpu.read_buffer(buffers.get(buffer).unwrap(), 16..end, None))
        .expect("the uploaded light reads back");
    let [r, g, b, intensity] = bytemuck::pod_read_unaligned::<GpuLight3D>(&bytes).color_intensity;
    Vec3::new(r, g, b) * intensity
}

/// A sun lights the sky and the ground with the linear light of its sRGB
/// color.
pub(super) fn check_sunlight(gpu: &GpuDevice) {
    // The linear light of sRGB 1, 0.5 and 0.25, and of white.
    for (color, light) in [
        (Vec3::new(1.0, 0.5, 0.25), Vec3::new(1.0, 0.214_041_14, 0.050_876_09)),
        (Vec3::ONE, Vec3::ONE),
    ] {
        let mut app = App::new();
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        app.world.register_component::<PointLight3D>("PointLight3D");
        app.world.register_component::<SpotLight3D>("SpotLight3D");
        app.world.register_component::<RectLight>("RectLight");
        app.world.register_component::<DiscLight>("DiscLight");
        spawn_light(
            &mut app,
            sun(AtmosphereLight::Primary, color, INTENSITY),
            towards(20.0, 30.0),
        );
        let expected = light * INTENSITY;
        let sky = atmosphere_lights(&app.world, 1.0)[0].illuminance();
        assert!(
            sky.abs_diff_eq(expected, 1e-3),
            "a sun of color {color} lights the sky with {sky}, expected {expected}"
        );
        assert_eq!(
            ground_light(&mut app.world, gpu),
            sky,
            "a sun of color {color} lights the ground as the sky"
        );
    }

    // Color temperature tints both the sky and the ground identically when enabled.
    for (enabled, kelvin) in [(false, 2_000.0), (true, 2_000.0), (true, 15_000.0)] {
        let mut app = App::new();
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        app.world.register_component::<PointLight3D>("PointLight3D");
        app.world.register_component::<SpotLight3D>("SpotLight3D");
        app.world.register_component::<RectLight>("RectLight");
        app.world.register_component::<DiscLight>("DiscLight");
        spawn_light(
            &mut app,
            sun(AtmosphereLight::Primary, Vec3::ONE, INTENSITY)
                .with_use_color_temperature(enabled)
                .with_color_temperature(kelvin)
                .unwrap(),
            towards(20.0, 30.0),
        );
        let expected =
            acacia_light3d::engine::linear_light_color(acacia_core::Color::WHITE, enabled, kelvin) * INTENSITY;
        let sky = atmosphere_lights(&app.world, 1.0)[0].illuminance();
        assert!(
            sky.abs_diff_eq(expected, 1e-2),
            "sun temp enabled={enabled} kelvin={kelvin}: sky={sky}, expected={expected}"
        );
        assert_eq!(
            ground_light(&mut app.world, gpu),
            sky,
            "sun temp enabled={enabled} kelvin={kelvin}: ground must match sky"
        );
    }
}
