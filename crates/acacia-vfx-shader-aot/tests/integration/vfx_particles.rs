//! CPU/GPU particle parity on a real graphics device.
//!
//! Two worlds play the same effect with the same seed, one on each backend;
//! every frame the GPU emitter's particles are read back and compared with
//! the CPU emitter's. Both backends draw from the same counter-based random
//! stream and replay the same frame plan, so the live set must match
//! exactly in size and each particle's state within float tolerance.

use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_app::{App, Time};
use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::{AssetId, AssetRef, AssetState, Entity, Vector3, Vector4};
use acacia_ecs::WorldTransform3D;
use acacia_loader::AssetServer;
use acacia_particles3d::{CpuParticleSystem3D, GpuParticleSystem3D, Particle3D, ParticleEmitParams3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_vfx::{
    ColorModifier, Curve, DragModifier, EmitterShapeDesc, GravityModifier, ModifierDesc, ParticleBackend,
    ParticleColor, ParticleEffect, ParticleSystemState, ParticleValue, RotationModifier, SimulationSpace, SizeModifier,
};
use glam::{EulerRot, Quat};

use super::vfx_parity_shared::{DT, FRAMES, SEED, close, library, step};

mod conformance;
mod draw;

/// A looping fountain using the shared core: rate emission from a cone,
/// random initial values, gravity, drag, and color, size and rotation over
/// lifetime (linear curves, which the GPU's curve rows reproduce exactly).
fn fountain(space: SimulationSpace) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 256;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = space;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(45.0);
    *acacia_vfx::engine::effect::shape_mut(&mut effect) = EmitterShapeDesc::Cone {
        angle: 0.4,
        radius: 0.5,
    };
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::range(0.4, 1.2);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::range(2.0, 4.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::range(0.1, 0.3);
    acacia_vfx::engine::effect::initial_mut(&mut effect).rotation = ParticleValue::range(0.0, 6.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).angular_velocity = ParticleValue::range(-1.0, 1.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).color =
        ParticleColor::constant(Vector4::new(1.0, 0.5, 0.2, 1.0));
    *acacia_vfx::engine::effect::modifiers_mut(&mut effect) = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vector3::new(0.0, -9.81, 0.0))),
        ModifierDesc::LinearDrag(DragModifier::new(0.5)),
        ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
            Curve::from_pairs([(0.0, Vector4::ONE), (1.0, Vector4::new(1.0, 0.0, 0.0, 0.0))]).unwrap(),
        ))),
        ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(
            Curve::from_pairs([(0.0, 1.0), (1.0, 0.25)]).unwrap(),
        ))),
        ModifierDesc::RotationOverLifetime(RotationModifier::new(ParticleValue::curve(
            Curve::from_pairs([(0.0, 0.0), (1.0, 1.5)]).unwrap(),
        ))),
    ];
    effect
}

/// Overrides that turn and spin a particle about every axis and give it
/// custom data, so the backends' quaternion math meets more than the
/// authored turns about +Y.
fn tumbling() -> ParticleEmitParams3D {
    ParticleEmitParams3D::new()
        .with_rotation(Quat::from_euler(EulerRot::YXZ, 0.4, -0.7, 1.1).to_script())
        .with_angular_velocity(Vector3::new(1.5, -0.5, 2.0))
        .with_custom_data(Vector4::new(0.25, -1.0, 3.5, 8.0))
}

/// Queue `count` particles with `params` on the system in a world from
/// [`fixture`].
fn emit_with(app: &mut App, entity: Entity, backend: ParticleBackend, count: u32, params: ParticleEmitParams3D) {
    match backend {
        ParticleBackend::Gpu => {
            app.world
                .get_component_mut::<GpuParticleSystem3D>(entity)
                .expect("the GPU emitter exists")
                .emit_with(count, params)
                .unwrap();
        }
        _ => {
            app.world
                .get_component_mut::<CpuParticleSystem3D>(entity)
                .expect("the CPU emitter exists")
                .emit_with(count, params)
                .unwrap();
        }
    }
}

/// One world playing `effect` on `backend`, the emitter at `transform`.
fn fixture(
    gpu: &acacia_gpu::GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    effect: &ParticleEffect,
    backend: ParticleBackend,
    transform: WorldTransform3D,
) -> (App, Entity) {
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let id = AssetId::new();
    let value = acacia_binary::to_value(effect).expect("the effect serializes");
    let server = app.world.resource_mut::<AssetServer>();
    let handle = server.load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    assert_eq!(handle.state(), AssetState::Loaded, "the effect loads synchronously");
    let entity = app.world.spawn();
    match backend {
        ParticleBackend::Gpu => {
            let emitter = GpuParticleSystem3D::from_ref(AssetRef::new(id)).with_seed(SEED);
            app.world.add_component(entity, emitter);
        }
        _ => {
            let emitter = CpuParticleSystem3D::from_ref(AssetRef::new(id)).with_seed(SEED);
            app.world.add_component(entity, emitter);
        }
    }
    app.world.add_component(entity, transform);
    (app, entity)
}

fn cpu_particles(app: &App, entity: Entity) -> Vec<Particle3D> {
    let mut out = Vec::new();
    app.world
        .get_component::<CpuParticleSystem3D>(entity)
        .expect("the CPU emitter exists")
        .particles_into(&mut out);
    out
}

fn sorted(mut particles: Vec<Particle3D>) -> Vec<Particle3D> {
    particles.sort_by(|a, b| a.lifetime.total_cmp(&b.lifetime).then(a.age.total_cmp(&b.age)));
    particles
}

fn assert_same(frame: usize, cpu: &Particle3D, gpu: &Particle3D) {
    let pairs = [
        ("lifetime", cpu.lifetime, gpu.lifetime),
        ("age", cpu.age, gpu.age),
        ("position.x", cpu.position.x, gpu.position.x),
        ("position.y", cpu.position.y, gpu.position.y),
        ("position.z", cpu.position.z, gpu.position.z),
        ("velocity.x", cpu.velocity.x, gpu.velocity.x),
        ("velocity.y", cpu.velocity.y, gpu.velocity.y),
        ("velocity.z", cpu.velocity.z, gpu.velocity.z),
        ("size", cpu.size, gpu.size),
        ("rotation.x", cpu.rotation.x, gpu.rotation.x),
        ("rotation.y", cpu.rotation.y, gpu.rotation.y),
        ("rotation.z", cpu.rotation.z, gpu.rotation.z),
        ("rotation.w", cpu.rotation.w, gpu.rotation.w),
        ("angular_velocity.x", cpu.angular_velocity.x, gpu.angular_velocity.x),
        ("angular_velocity.y", cpu.angular_velocity.y, gpu.angular_velocity.y),
        ("angular_velocity.z", cpu.angular_velocity.z, gpu.angular_velocity.z),
        ("custom_data.x", cpu.custom_data.x, gpu.custom_data.x),
        ("custom_data.y", cpu.custom_data.y, gpu.custom_data.y),
        ("custom_data.z", cpu.custom_data.z, gpu.custom_data.z),
        ("custom_data.w", cpu.custom_data.w, gpu.custom_data.w),
        ("color.r", cpu.color.x, gpu.color.x),
        ("color.g", cpu.color.y, gpu.color.y),
        ("color.b", cpu.color.z, gpu.color.z),
        ("color.a", cpu.color.w, gpu.color.w),
    ];
    for (name, expected, actual) in pairs {
        assert!(
            close(expected, actual),
            "frame {frame}: {name} differs: CPU {expected}, GPU {actual}\nCPU {cpu:?}\nGPU {gpu:?}"
        );
    }
}

fn assert_parity(space: SimulationSpace, transform: WorldTransform3D) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let effect = fountain(space);
    let (mut cpu_app, cpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Cpu, transform);
    let (mut gpu_app, on_gpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Gpu, transform);
    let mut peak = 0;
    for frame in 0..FRAMES {
        if frame % 10 == 3 {
            emit_with(&mut cpu_app, cpu, ParticleBackend::Cpu, 2, tumbling());
            emit_with(&mut gpu_app, on_gpu, ParticleBackend::Gpu, 2, tumbling());
        }
        step(&mut cpu_app);
        step(&mut gpu_app);
        let expected = sorted(cpu_particles(&cpu_app, cpu));
        let actual = sorted(
            acacia_particles3d::engine::read_gpu_particles(&gpu_app.world, on_gpu)
                .unwrap_or_else(|| panic!("frame {frame}: the GPU emitter holds a device slot")),
        );
        assert_eq!(
            expected.len(),
            actual.len(),
            "frame {frame}: the backends hold different live sets"
        );
        for (cpu, gpu) in expected.iter().zip(&actual) {
            assert_same(frame, cpu, gpu);
        }
        peak = peak.max(expected.len());
    }
    assert!(peak > 20, "the fixture spawned particles ({peak} at most)");
}

#[test]
fn gpu_particles_match_the_cpu_backend_in_world_space() {
    assert_parity(SimulationSpace::World, WorldTransform3D::identity());
}

#[test]
fn gpu_particles_match_the_cpu_backend_in_a_moved_local_frame() {
    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(3.0, -1.0, 2.0))
        .with_local_rotation((Quat::from_rotation_z(0.7) * Quat::from_rotation_x(-0.3)).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();
    assert_parity(SimulationSpace::Local, transform);
}

/// Set the system's own cap in a world from [`fixture`].
fn set_max_particles(app: &mut App, entity: Entity, backend: ParticleBackend, max_particles: u32) {
    match backend {
        ParticleBackend::Gpu => {
            app.world
                .get_component_mut::<GpuParticleSystem3D>(entity)
                .expect("the GPU emitter exists")
                .set_max_particles(max_particles);
        }
        _ => {
            app.world
                .get_component_mut::<CpuParticleSystem3D>(entity)
                .expect("the CPU emitter exists")
                .set_max_particles(max_particles);
        }
    }
}

#[test]
fn a_changed_cap_resizes_both_backends_alike() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(90.0);
    let at = WorldTransform3D::identity();
    let (mut cpu_app, cpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Cpu, at);
    let (mut gpu_app, on_gpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Gpu, at);
    // Saturate a small cap, grow it while full, then lower it below the
    // live count.
    let caps = [(0, 16), (20, 64), (40, 8)];
    let mut counts = Vec::new();
    // Every particle lives at most 1.2 s (36 frames), so the last frames
    // hold only particles spawned under the lowered cap.
    for frame in 0..85 {
        if let Some(&(_, cap)) = caps.iter().find(|(at, _)| *at == frame) {
            set_max_particles(&mut cpu_app, cpu, ParticleBackend::Cpu, cap);
            set_max_particles(&mut gpu_app, on_gpu, ParticleBackend::Gpu, cap);
        }
        step(&mut cpu_app);
        step(&mut gpu_app);
        let expected = sorted(cpu_particles(&cpu_app, cpu));
        let actual = sorted(
            acacia_particles3d::engine::read_gpu_particles(&gpu_app.world, on_gpu)
                .unwrap_or_else(|| panic!("frame {frame}: the GPU emitter holds a device slot")),
        );
        assert_eq!(
            expected.len(),
            actual.len(),
            "frame {frame}: the backends hold different live sets"
        );
        for (cpu, gpu) in expected.iter().zip(&actual) {
            assert_same(frame, cpu, gpu);
        }
        counts.push(expected.len());
    }
    assert_eq!(counts[..20].iter().max(), Some(&16), "the first cap fills");
    assert!(
        counts[20..40].iter().any(|&count| count > 16),
        "the grown cap admits more"
    );
    for frame in 41..85 {
        assert!(
            counts[frame] <= counts[frame - 1].max(8),
            "frame {frame}: nothing spawns above the lowered cap"
        );
    }
    assert!(counts[84] <= 8, "the lowered cap drains ({})", counts[84]);
}

/// The state of the system of `backend` in a world from [`fixture`].
fn state(app: &App, entity: Entity, backend: ParticleBackend) -> ParticleSystemState {
    match backend {
        ParticleBackend::Gpu => app
            .world
            .get_component::<GpuParticleSystem3D>(entity)
            .expect("the GPU emitter exists")
            .state(),
        _ => app
            .world
            .get_component::<CpuParticleSystem3D>(entity)
            .expect("the CPU emitter exists")
            .state(),
    }
}

#[test]
fn a_finite_effect_finishes_on_the_gpu_no_sooner_than_on_the_cpu() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = false;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).duration = Some(0.5);
    for readback in [true, false] {
        let at = WorldTransform3D::identity();
        let (mut cpu_app, cpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Cpu, at);
        let (mut gpu_app, on_gpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Gpu, at);
        acacia_vfx::engine::set_gpu_particle_readback(&mut gpu_app.world, readback);
        // One particle outlives every lifetime the effect itself draws.
        let long = ParticleEmitParams3D::new().with_lifetime(2.0);
        cpu_app
            .world
            .get_component_mut::<CpuParticleSystem3D>(cpu)
            .expect("the CPU emitter exists")
            .emit_with(1, long)
            .unwrap();
        gpu_app
            .world
            .get_component_mut::<GpuParticleSystem3D>(on_gpu)
            .expect("the GPU emitter exists")
            .emit_with(1, long)
            .unwrap();
        let (mut cpu_done, mut gpu_done) = (None, None);
        for frame in 0..150 {
            step(&mut cpu_app);
            step(&mut gpu_app);
            if state(&cpu_app, cpu, ParticleBackend::Cpu) == ParticleSystemState::Stopped {
                cpu_done.get_or_insert(frame);
            }
            if state(&gpu_app, on_gpu, ParticleBackend::Gpu) == ParticleSystemState::Stopped {
                gpu_done.get_or_insert(frame);
            }
        }
        let cpu_done = cpu_done.expect("the CPU system finishes");
        let gpu_done = gpu_done.unwrap_or_else(|| panic!("readback {readback}: the GPU system finishes"));
        assert!(
            gpu_done >= cpu_done,
            "readback {readback}: the GPU system finished at frame {gpu_done}, before the last particle died at frame {cpu_done}"
        );
    }
}
