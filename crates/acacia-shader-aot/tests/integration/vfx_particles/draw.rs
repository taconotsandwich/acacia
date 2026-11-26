//! A GPU emitter's particles drawn into a camera's frame on a real device.

use acacia_app::Time;
use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::{AssetId, AssetRef};
use acacia_ecs::GlobalTransform3D;
use acacia_loader::AssetServer;
use acacia_particles3d::{EmitParams3D, GpuParticleSystem3D};
use acacia_vfx::{ParticleEffect, ParticleValue, SimulationSpace};
use glam::{Vec3, Vec4};

use crate::mixed_camera_jobs::{Pixel, bare_mixed_app_with, pixel, render};

#[test]
fn a_gpu_emitter_draws_its_billboards_into_the_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _) = bare_mixed_app_with(
        &gpu,
        false,
        &[("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS)],
    );
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);

    let mut effect = ParticleEffect::default();
    effect.lifecycle.max_particles = 8;
    effect.lifecycle.looping = true;
    effect.lifecycle.simulation_space = SimulationSpace::World;
    effect.emission.rate_over_time = ParticleValue::constant(0.0);
    effect.initial.lifetime = ParticleValue::constant(10.0);
    let id = AssetId::new();
    let value = acacia_binary::to_value(&effect).expect("the effect serializes");
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    let emitter = app.world.spawn();
    app.world
        .add_component(emitter, GpuParticleSystem3D::from_ref(AssetRef::new(id)));
    app.world
        .add_component(emitter, GlobalTransform3D::default());

    let frame = |app: &mut acacia_app::App| {
        app.world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(super::DT);
        render(app, &target, &gpu)
    };
    for _ in 0..2 {
        frame(&mut app);
    }
    // One white particle five units in front of the camera, over the middle
    // of the frame and clear of its edge, still for as long as the test runs.
    app.world
        .get_component_mut::<GpuParticleSystem3D>(emitter)
        .unwrap()
        .emit_with(
            1,
            EmitParams3D::new()
                .with_position(Vec3::new(0.0, 0.0, 5.0))
                .with_velocity(Vec3::ZERO)
                .with_size(2.0)
                .with_color(Vec4::ONE),
        );
    for step in 0..3 {
        let pixels = frame(&mut app);
        let (edge, middle) = (pixel(&pixels, 1), pixel(&pixels, 32));
        assert!(
            Pixel::Reddish.matches(edge),
            "frame {step}: the camera's clear is drawn beside the particle, got {edge:?}"
        );
        assert!(
            middle[3] == 255 && !Pixel::Reddish.matches(middle),
            "frame {step}: the particle is drawn over the middle, got {middle:?}"
        );
    }
}
