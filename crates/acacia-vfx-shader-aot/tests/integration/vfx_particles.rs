//! CPU/GPU particle parity on a real graphics device.
//!
//! Two worlds play the same effect with the same seed, one on each backend;
//! every frame the GPU emitter's particles are read back and compared with
//! the CPU emitter's. Both backends draw from the same counter-based random
//! stream and replay the same frame plan, so the live set must match
//! exactly in size and each particle's state within float tolerance.

use std::sync::Arc;

use acacia_app::{App, FrameExecution, Time};
use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::GlobalTransform3D;
use acacia_loader::{AssetServer, HandleState};
use acacia_particles3d::{CpuParticleSystem3D, EmitParams3D, GpuParticleSystem3D, Particle3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use acacia_vfx::{
    ColorModifier, Curve, DragModifier, EmitterShapeDesc, EmitterState, Gradient, GravityModifier,
    ModifierDesc, ParticleBackend, ParticleColor, ParticleEffect, ParticleValue, SimulationSpace,
    SizeModifier,
};
use glam::{Quat, Vec3, Vec4};

mod conformance;
mod draw;

pub(super) const DT: f32 = 1.0 / 30.0;
pub(super) const FRAMES: usize = 45;
pub(super) const SEED: u64 = 0x5eed;

pub(super) fn library(gpu: &acacia_gpu::GpuDevice) -> Arc<ShaderLibrary> {
    let backend = match gpu.backend().id {
        acacia_gpu::BackendId::METAL => ShaderBackend::Metal,
        acacia_gpu::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_gpu::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported particle fixture backend: {backend:?}"),
    };
    let registries: &[(&str, &[acacia_shader::ShaderVariantSet])] =
        &[("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS)];
    Arc::new(build_shader_library(registries, &[backend]).unwrap())
}

/// A looping fountain using the shared core: rate emission from a cone,
/// random initial values, gravity, drag, and color and size over lifetime
/// (linear curves, which the GPU's curve rows reproduce exactly).
fn fountain(space: SimulationSpace) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    effect.lifecycle.max_particles = 256;
    effect.lifecycle.looping = true;
    effect.lifecycle.simulation_space = space;
    effect.emission.rate_over_time = ParticleValue::constant(45.0);
    effect.shape = EmitterShapeDesc::Cone {
        angle: 0.4,
        radius: 0.5,
    };
    effect.initial.lifetime = ParticleValue::range(0.4, 1.2);
    effect.initial.speed = ParticleValue::range(2.0, 4.0);
    effect.initial.size = ParticleValue::range(0.1, 0.3);
    effect.initial.rotation = ParticleValue::range(0.0, 6.0);
    effect.initial.angular_velocity = ParticleValue::range(-1.0, 1.0);
    effect.initial.color = ParticleColor::constant(Vec4::new(1.0, 0.5, 0.2, 1.0));
    effect.modifiers = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vec3::new(0.0, -9.81, 0.0))),
        ModifierDesc::LinearDrag(DragModifier::new(0.5)),
        ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
            Gradient::from_pairs([(0.0, Vec4::ONE), (1.0, Vec4::new(1.0, 0.0, 0.0, 0.0))]),
        ))),
        ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(Curve::from_pairs(
            [(0.0, 1.0), (1.0, 0.25)],
        )))),
    ];
    effect
}

/// One world playing `effect` on `backend`, the emitter at `transform`.
fn fixture(
    gpu: &acacia_gpu::GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    effect: &ParticleEffect,
    backend: ParticleBackend,
    transform: GlobalTransform3D,
) -> (App, Entity) {
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
    app.world.insert_resource(Time::new());
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    let id = AssetId::new();
    let value = acacia_binary::to_value(effect).expect("the effect serializes");
    let server = app.world.resource_mut::<AssetServer>();
    let handle =
        server.load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    assert_eq!(
        handle.state(),
        HandleState::Loaded,
        "the effect loads synchronously"
    );
    let entity = app.world.spawn();
    match backend {
        ParticleBackend::Gpu => {
            let mut emitter = GpuParticleSystem3D::from_ref(AssetRef::new(id));
            emitter.seed = SEED;
            app.world.add_component(entity, emitter);
        }
        _ => {
            let mut emitter = CpuParticleSystem3D::from_ref(AssetRef::new(id));
            emitter.seed = SEED;
            app.world.add_component(entity, emitter);
        }
    }
    app.world.add_component(entity, transform);
    (app, entity)
}

pub(super) fn step(app: &mut App) {
    app.world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(DT);
    app.run_frame(FrameExecution::UpdateOnly);
    acacia_vfx::unstable::run_gpu_particles(&mut app.world);
}

fn cpu_particles(app: &App, entity: Entity) -> Vec<Particle3D> {
    let mut out = Vec::new();
    app.world
        .get_component::<CpuParticleSystem3D>(entity)
        .expect("the CPU emitter exists")
        .read_particles(&mut out);
    out
}

fn sorted(mut particles: Vec<Particle3D>) -> Vec<Particle3D> {
    particles.sort_by(|a, b| {
        a.lifetime
            .total_cmp(&b.lifetime)
            .then(a.age.total_cmp(&b.age))
    });
    particles
}

pub(super) fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2e-3 * (1.0 + a.abs().max(b.abs()))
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
        ("rotation", cpu.rotation, gpu.rotation),
        (
            "angular_velocity",
            cpu.angular_velocity,
            gpu.angular_velocity,
        ),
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

fn assert_parity(space: SimulationSpace, transform: GlobalTransform3D) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let effect = fountain(space);
    let (mut cpu_app, cpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Cpu, transform);
    let (mut gpu_app, on_gpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Gpu, transform);
    let mut peak = 0;
    for frame in 0..FRAMES {
        step(&mut cpu_app);
        step(&mut gpu_app);
        let expected = sorted(cpu_particles(&cpu_app, cpu));
        let actual = sorted(
            acacia_particles3d::unstable::read_gpu_particles(&gpu_app.world, on_gpu)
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
    assert_parity(SimulationSpace::World, GlobalTransform3D::identity());
}

#[test]
fn gpu_particles_match_the_cpu_backend_in_a_moved_local_frame() {
    let transform = GlobalTransform3D {
        position: Vec3::new(3.0, -1.0, 2.0),
        rotation: Quat::from_rotation_z(0.7) * Quat::from_rotation_x(-0.3),
        scale: Vec3::ONE,
    };
    assert_parity(SimulationSpace::Local, transform);
}

/// Set the system's own cap in a world from [`fixture`].
fn set_max_particles(app: &mut App, entity: Entity, backend: ParticleBackend, max_particles: u32) {
    match backend {
        ParticleBackend::Gpu => {
            app.world
                .get_component_mut::<GpuParticleSystem3D>(entity)
                .expect("the GPU emitter exists")
                .max_particles = max_particles;
        }
        _ => {
            app.world
                .get_component_mut::<CpuParticleSystem3D>(entity)
                .expect("the CPU emitter exists")
                .max_particles = max_particles;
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
    effect.emission.rate_over_time = ParticleValue::constant(90.0);
    let at = GlobalTransform3D::identity();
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
            acacia_particles3d::unstable::read_gpu_particles(&gpu_app.world, on_gpu)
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
fn state(app: &App, entity: Entity, backend: ParticleBackend) -> EmitterState {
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
    effect.lifecycle.looping = false;
    effect.lifecycle.duration = Some(0.5);
    for readback in [true, false] {
        let at = GlobalTransform3D::identity();
        let (mut cpu_app, cpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Cpu, at);
        let (mut gpu_app, on_gpu) = fixture(&gpu, &shaders, &effect, ParticleBackend::Gpu, at);
        acacia_vfx::unstable::set_gpu_particle_readback(&mut gpu_app.world, readback);
        // One particle outlives every lifetime the effect itself draws.
        let long = EmitParams3D::new().with_lifetime(2.0);
        cpu_app
            .world
            .get_component_mut::<CpuParticleSystem3D>(cpu)
            .expect("the CPU emitter exists")
            .emit_with(1, long);
        gpu_app
            .world
            .get_component_mut::<GpuParticleSystem3D>(on_gpu)
            .expect("the GPU emitter exists")
            .emit_with(1, long);
        let (mut cpu_done, mut gpu_done) = (None, None);
        for frame in 0..150 {
            step(&mut cpu_app);
            step(&mut gpu_app);
            if state(&cpu_app, cpu, ParticleBackend::Cpu) == EmitterState::Stopped {
                cpu_done.get_or_insert(frame);
            }
            if state(&gpu_app, on_gpu, ParticleBackend::Gpu) == EmitterState::Stopped {
                gpu_done.get_or_insert(frame);
            }
        }
        let cpu_done = cpu_done.expect("the CPU system finishes");
        let gpu_done =
            gpu_done.unwrap_or_else(|| panic!("readback {readback}: the GPU system finishes"));
        assert!(
            gpu_done >= cpu_done,
            "readback {readback}: the GPU system finished at frame {gpu_done}, before the last particle died at frame {cpu_done}"
        );
    }
}
