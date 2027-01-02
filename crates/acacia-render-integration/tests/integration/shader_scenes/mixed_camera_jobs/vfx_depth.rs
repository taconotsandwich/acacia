use super::*;
use acacia_core::{AssetRef, Vector3, Vector4};
use acacia_loader::AssetServer;
use acacia_particles3d::{CpuParticleSystem3D, GpuParticleSystem3D};
use acacia_vfx::{ParticleColor, ParticleEffect, ParticleValue};

const VFX: Extra = Extra {
    registries: &[("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS)],
    setup: |_| {},
};

fn assert_scaled_depth(on_gpu: bool) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for scale in [0.5, 1.5] {
            for in_front in [false, true] {
                let (mut app, target, _, _) = world_space_app(&gpu, samples, glowing_blue(), VFX);
                app.world.resource_mut::<RenderTargetSettings>().render_scale = scale;
                let reference = pixel(&render(&mut app, &target, &gpu), 24);
                assert!(
                    Pixel::Bluish.matches(reference),
                    "want the reference blue mesh, got {reference:?}"
                );
                app.add_resource(acacia_app::engine::TimeState::new().into_time());
                app.add_plugin(acacia_particles3d::ParticlePlugin3D);
                app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
                let mut effect = ParticleEffect::default();
                acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
                acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
                acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
                acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
                acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(16.0);
                acacia_vfx::engine::effect::initial_mut(&mut effect).color =
                    ParticleColor::constant(Vector4::new(1.0, 0.0, 0.0, 1.0));
                let id = AssetId::new();
                let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).unwrap()).unwrap();
                let handle = app
                    .world
                    .resource_mut::<AssetServer>()
                    .load_from_bytes::<ParticleEffect>(id, &bytes);
                assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
                let emitter = app.world.spawn();
                if on_gpu {
                    let mut system = GpuParticleSystem3D::from_ref(AssetRef::new(id));
                    system.emit(1);
                    app.world.add_component(emitter, system);
                } else {
                    let mut system = CpuParticleSystem3D::from_ref(AssetRef::new(id));
                    system.emit(1);
                    app.world.add_component(emitter, system);
                }
                app.world.add_component(
                    emitter,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::new(-16.0, 0.0, if in_front { 20.0 } else { 0.0 }))
                        .to_world(),
                );
                acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
                    .advance_seconds_before_schedule(1.0 / 60.0);
                let pixels = render(&mut app, &target, &gpu);
                let got = pixel(&pixels, 24);
                let matches = if in_front {
                    Pixel::Is([255, 0, 0, 255]).matches(got)
                } else {
                    got.iter().zip(reference).all(|(got, want)| got.abs_diff(want) <= 2)
                };
                assert!(
                    matches,
                    "GPU particles {on_gpu}, scale {scale}, samples {samples}, front {in_front}: got {got:?}, want particles depth-tested against the scaled scene"
                );
                assert!(
                    Pixel::ToneMappedWhite.matches(pixel(&pixels, 40)),
                    "VFX must preserve the scene outside the particle"
                );
            }
        }
    }
}

#[test]
fn cpu_particles_test_against_scene_depth_at_each_scale_and_sample_count() {
    assert_scaled_depth(false);
}

#[test]
fn gpu_particles_test_against_scene_depth_at_each_scale_and_sample_count() {
    assert_scaled_depth(true);
}
