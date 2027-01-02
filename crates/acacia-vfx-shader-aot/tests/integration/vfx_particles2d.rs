//! CPU/GPU particle parity for 2D emitters on a real device.
//!
//! The 2D counterpart of [`super::vfx_particles`]: the planar shapes, the
//! in-plane curl noise and a node turned about `+Z` must release and move
//! the same particles on both backends.

use std::sync::Arc;

use acacia_app::App;
use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::{AssetId, AssetRef, AssetState, Entity, Vector2, Vector3, Vector4};
use acacia_ecs::WorldTransform2D;
use acacia_loader::AssetServer;
use acacia_particles2d::{CpuParticleSystem2D, GpuParticleSystem2D, Particle2D, ParticleEmitParams2D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_vfx::{
    ColorModifier, Curve, DragModifier, EmitterShapeDesc, GravityModifier, ModifierDesc, NoiseModifier,
    ParticleBackend, ParticleColor, ParticleEffect, ParticleValue, SimulationSpace,
};

use super::vfx_parity_shared::{FRAMES, SEED, close, library, step};

/// A looping 2D spray from `shape`: rate emission, random initial values,
/// gravity, drag, in-plane noise and color over lifetime.
fn spray(shape: EmitterShapeDesc, space: SimulationSpace) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 256;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = space;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(45.0);
    *acacia_vfx::engine::effect::shape_mut(&mut effect) = shape;
    acacia_vfx::engine::effect::shape_options_mut(&mut effect).rotation = Vector3::new(0.0, 0.0, 0.4);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::range(0.4, 1.2);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::range(1.0, 3.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::range(0.1, 0.3);
    acacia_vfx::engine::effect::initial_mut(&mut effect).rotation = ParticleValue::range(0.0, 6.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).angular_velocity = ParticleValue::range(-1.0, 1.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).color =
        ParticleColor::constant(Vector4::new(0.2, 0.6, 1.0, 1.0));
    let mut noise = NoiseModifier::default();
    noise.amplitude = ParticleValue::constant(2.0);
    noise.frequency = 0.8;
    noise.octaves = 2;
    noise.scroll_speed = 0.5;
    *acacia_vfx::engine::effect::modifiers_mut(&mut effect) = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vector3::new(0.0, -4.0, 0.0))),
        ModifierDesc::LinearDrag(DragModifier::new(0.3)),
        ModifierDesc::Noise(noise),
        ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
            Curve::from_pairs([(0.0, Vector4::ONE), (1.0, Vector4::new(0.0, 0.0, 1.0, 0.0))]).unwrap(),
        ))),
    ];
    effect
}

/// One world playing `effect` on `backend`, the 2D emitter at `transform`.
fn fixture(
    gpu: &acacia_gpu::GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    effect: &ParticleEffect,
    backend: ParticleBackend,
    transform: WorldTransform2D,
) -> (App, Entity) {
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(acacia_particles2d::ParticlePlugin2D);
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    let id = AssetId::new();
    let value = acacia_binary::to_value(effect).expect("the effect serializes");
    let server = app.world.resource_mut::<AssetServer>();
    let handle = server.load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    assert_eq!(handle.state(), AssetState::Loaded, "the effect loads synchronously");
    let entity = app.world.spawn();
    match backend {
        ParticleBackend::Gpu => {
            let emitter = GpuParticleSystem2D::from_ref(AssetRef::new(id)).with_seed(SEED);
            app.world.add_component(entity, emitter);
        }
        _ => {
            let emitter = CpuParticleSystem2D::from_ref(AssetRef::new(id)).with_seed(SEED);
            app.world.add_component(entity, emitter);
        }
    }
    app.world.add_component(entity, transform);
    (app, entity)
}

/// Overrides that turn, spin and tag a particle.
fn tagged() -> ParticleEmitParams2D {
    ParticleEmitParams2D::new()
        .with_rotation(2.5)
        .with_angular_velocity(-3.0)
        .with_custom_data(Vector4::new(0.25, -1.0, 3.5, 8.0))
}

/// Queue `count` particles with `params` on the system in a world from
/// [`fixture`].
fn emit_with(app: &mut App, entity: Entity, backend: ParticleBackend, count: u32, params: ParticleEmitParams2D) {
    match backend {
        ParticleBackend::Gpu => {
            app.world
                .get_component_mut::<GpuParticleSystem2D>(entity)
                .expect("the GPU emitter exists")
                .emit_with(count, params)
                .unwrap();
        }
        _ => {
            app.world
                .get_component_mut::<CpuParticleSystem2D>(entity)
                .expect("the CPU emitter exists")
                .emit_with(count, params)
                .unwrap();
        }
    }
}

fn cpu_particles(app: &App, entity: Entity) -> Vec<Particle2D> {
    let mut out = Vec::new();
    app.world
        .get_component::<CpuParticleSystem2D>(entity)
        .expect("the CPU emitter exists")
        .particles_into(&mut out);
    out
}

fn sorted(mut particles: Vec<Particle2D>) -> Vec<Particle2D> {
    particles.sort_by(|a, b| a.lifetime.total_cmp(&b.lifetime).then(a.age.total_cmp(&b.age)));
    particles
}

fn assert_same(frame: usize, cpu: &Particle2D, gpu: &Particle2D) {
    let pairs = [
        ("lifetime", cpu.lifetime, gpu.lifetime),
        ("age", cpu.age, gpu.age),
        ("position.x", cpu.position.x, gpu.position.x),
        ("position.y", cpu.position.y, gpu.position.y),
        ("velocity.x", cpu.velocity.x, gpu.velocity.x),
        ("velocity.y", cpu.velocity.y, gpu.velocity.y),
        ("size", cpu.size, gpu.size),
        ("rotation", cpu.rotation, gpu.rotation),
        ("angular_velocity", cpu.angular_velocity, gpu.angular_velocity),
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

fn assert_parity(effect: &ParticleEffect, transform: WorldTransform2D) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let (mut cpu_app, cpu) = fixture(&gpu, &shaders, effect, ParticleBackend::Cpu, transform);
    let (mut gpu_app, on_gpu) = fixture(&gpu, &shaders, effect, ParticleBackend::Gpu, transform);
    let mut peak = 0;
    for frame in 0..FRAMES {
        if frame % 10 == 3 {
            emit_with(&mut cpu_app, cpu, ParticleBackend::Cpu, 2, tagged());
            emit_with(&mut gpu_app, on_gpu, ParticleBackend::Gpu, 2, tagged());
        }
        step(&mut cpu_app);
        step(&mut gpu_app);
        let expected = sorted(cpu_particles(&cpu_app, cpu));
        let actual = sorted(
            acacia_particles2d::engine::read_gpu_particles(&gpu_app.world, on_gpu)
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
fn gpu_2d_particles_match_the_cpu_backend_from_a_circle() {
    let effect = spray(EmitterShapeDesc::Circle { radius: 0.5 }, SimulationSpace::World);
    assert_parity(&effect, WorldTransform2D::identity());
}

#[test]
fn gpu_2d_particles_match_the_cpu_backend_from_a_rectangle_in_a_turned_frame() {
    let effect = spray(
        EmitterShapeDesc::Rectangle {
            half_extents: Vector2::new(1.0, 0.25),
        },
        SimulationSpace::Local,
    );
    let transform = acacia_ecs::Transform2D::identity()
        .with_local_position(Vector2::new(3.0, -1.0))
        .with_local_rotation(0.7)
        .with_local_scale(Vector2::ONE)
        .to_world();
    assert_parity(&effect, transform);
}

#[test]
fn gpu_2d_particles_match_the_cpu_backend_from_an_edge() {
    let effect = spray(EmitterShapeDesc::Edge { length: 2.0 }, SimulationSpace::World);
    let transform = acacia_ecs::Transform2D::identity()
        .with_local_position(Vector2::new(-2.0, 1.0))
        .with_local_rotation(-0.5)
        .with_local_scale(Vector2::ONE)
        .to_world();
    assert_parity(&effect, transform);
}
