use acacia_app::{App, FrameExecution, Time};
use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::{AssetId, AssetRef, Entity, Vector3, Vector4};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_loader::AssetServer;
use acacia_particles3d::{CpuParticleSystem3D, GpuParticleSystem3D};
use acacia_render::FrameTarget;
use acacia_vfx::{CollisionMode, ParticleColor, ParticleEffect, ParticleValue, SimulationSpace};

use super::{counting_device, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::{Pixel, bare_mixed_app_with, pixel, render};

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;
/// The frame time of the frames that spawn the particles.
const DT: f32 = 1.0 / 30.0;

/// A mixed app that draws CPU particles over its 3D view.
fn vfx_app(gpu: &GpuDevice) -> (App, FrameTarget) {
    let (mut app, target, _) =
        bare_mixed_app_with(gpu, false, &[("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS)]);
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
    (app, target)
}

/// Green particles two world units across that sit still where they spawn,
/// at the emitter, and follow it when it moves.
fn still_green_particles() -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 8;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::Local;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(60.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(1000.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(2.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).color =
        ParticleColor::constant(Vector4::new(0.0, 1.0, 0.0, 1.0));
    effect
}

/// A CPU emitter of [`still_green_particles`] at `x` and z = 10, where the
/// camera of a mixed app, at the origin looking along +z, sees it on its
/// middle row.
fn spawn_emitter(app: &mut App, x: f32, gpu_particles: bool) -> Entity {
    let id = AssetId::new();
    let mut effect = still_green_particles();
    if gpu_particles {
        acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 128;
        acacia_vfx::engine::effect::collision_mut(&mut effect).mode = CollisionMode::Depth;
        acacia_vfx::engine::effect::collision_mut(&mut effect).response = true;
    }
    let value = acacia_binary::to_value(&effect).expect("the effect serializes");
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    let entity = app.world.spawn();
    if gpu_particles {
        app.world
            .add_component(entity, GpuParticleSystem3D::from_ref(AssetRef::new(id)));
    } else {
        app.world
            .add_component(entity, CpuParticleSystem3D::from_ref(AssetRef::new(id)));
    }
    app.world.add_component(entity, at(x));
    entity
}

fn at(x: f32) -> WorldTransform3D {
    acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(x, 0.0, 10.0))
        .to_world()
}

/// Runs a frame `dt` seconds after the one before.
fn step(app: &mut App, dt: f32) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(dt);
    app.run_frame(FrameExecution::UpdateAndRender);
}

/// The writes of the still frames of a [`vfx_app`] whose camera sees
/// particles that do not change, or no particles: a few frames spawn them,
/// then time stops.
fn still_frame_writes(gpu: &GpuDevice, particles: bool) -> Vec<(u64, u64)> {
    let (mut app, _) = vfx_app(gpu);
    if particles {
        spawn_emitter(&mut app, 0.0, false);
    }
    for _ in 0..4 {
        step(&mut app, DT);
    }
    let written = frame_writes(gpu, FRAMES, || step(&mut app, 0.0));
    written[STILL_FROM..].iter().map(|writes| writes.total()).collect()
}

#[test]
fn still_frames_write_no_particle_view_instances_or_draws() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let bare = still_frame_writes(&gpu, false);
    let drawn = still_frame_writes(&gpu, true);
    // Temporal camera uniforms change even in a still scene: PreRender and
    // output preparation each upload them. Drawing the particles adds no
    // writes for their unchanged view, instances or draw uniforms.
    let camera_bytes = 2 * std::mem::size_of::<acacia_material::CameraUniforms>() as u64;
    assert_eq!(bare, vec![(2, camera_bytes); FRAMES - STILL_FROM]);
    assert_eq!(drawn, bare);
}

#[test]
fn moving_particles_draw_where_each_frame_puts_them() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut app, target) = vfx_app(&gpu);
    let entity = spawn_emitter(&mut app, 0.0, false);
    for _ in 0..4 {
        step(&mut app, DT);
    }
    // The 60 degree view spans x in [-5.8, 5.8] at z = 10, so x = -3 lands
    // about 16 pixels right of the middle and x = 3 as far left.
    for frame in 0..FRAMES {
        let (x, drawn, clear) = if frame % 2 == 0 { (-3.0, 49, 15) } else { (3.0, 15, 49) };
        *app.world.get_component_mut::<WorldTransform3D>(entity).unwrap() = at(x);
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DT);
        let pixels = render(&mut app, &target, &gpu);
        let (on, off) = (pixel(&pixels, drawn), pixel(&pixels, clear));
        assert!(
            Pixel::Greenish.matches(on) && Pixel::Reddish.matches(off),
            "frame {frame}: particles at x = {x} give {on:?} at {drawn}, {off:?} at {clear}"
        );
    }
}

#[test]
fn gpu_steps_collision_and_spawn_records_use_direct_writes() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let (mut camera_app, _) = vfx_app(&gpu);
    for _ in 0..4 {
        step(&mut camera_app, DT);
    }
    let camera_writes = frame_writes(&gpu, FRAMES, || step(&mut camera_app, DT));
    let (mut app, _) = vfx_app(&gpu);
    acacia_vfx::engine::set_gpu_particle_readback(&mut app.world, false);
    let emitter = spawn_emitter(&mut app, 0.0, true);
    for _ in 0..4 {
        step(&mut app, DT);
    }
    gpu.poll_wait().unwrap();
    let mut index = 0;
    let written = frame_writes(&gpu, FRAMES, || {
        index += 1;
        step(&mut app, if index % 2 == 0 { DT } else { DT / 2.0 });
    });
    let particles = acacia_particles3d::engine::read_gpu_particles(&app.world, emitter).expect("the GPU emitter ran");
    assert!(!particles.is_empty(), "the upload regression must run live kernels");
    for (frame, camera) in written[STILL_FROM..].iter().zip(&camera_writes[STILL_FROM..]) {
        assert!(
            frame.total().0 >= camera.total().0 + 3,
            "step ring, collision and spawn records: {written:?}"
        );
        if gpu.backend().id != acacia_rhi::BackendId::WGPU {
            // Temporal camera uploads may be staged; particle records add
            // only direct writes to the camera-only frame.
            assert_eq!(frame.staged, camera.staged, "{written:?}; camera {camera_writes:?}");
            assert!(frame.direct.0 >= camera.direct.0 + 3, "{written:?}");
        }
    }
}
