//! CPU and GPU emitters drawn through `draw_gpu.wgsl` on a real device.

use acacia_app::Time;
use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::engine::ToScript;
use acacia_core::{Asset, AssetId, AssetRef, Vector3, Vector4};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_mesh::{Mesh, MeshLoader, encode_mesh};
use acacia_particles3d::{CpuParticleSystem3D, GpuParticleSystem3D, ParticleEmitParams3D};
use acacia_vfx::{
    Curve, MeshRef, ParticleBackend, ParticleEffect, ParticleValue, RenderMode, SimulationSpace, SortMode,
};
use glam::{EulerRot, Quat};

use crate::vfx_fixture::{Pixel, bare_vfx_app, pixel, render};

fn load_effect(app: &mut acacia_app::App, effect: &ParticleEffect) -> AssetId {
    let id = AssetId::new();
    let value = acacia_binary::to_value(effect).expect("the effect serializes");
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    id
}

/// Load a cube the way a project holds one: with a catalog entry, which an
/// effect needs to resolve its mesh dependency.
fn load_cube_mesh(app: &mut acacia_app::App) -> AssetId {
    let id = AssetId::new();
    let mesh = acacia_mesh::primitives::cube_mesh();
    let bytes = encode_mesh(&mesh).expect("the mesh encodes");
    let catalog = format!(
        r#"
schema = {TOML_CATALOG_SCHEMA}

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "{type_name}"
content_group = 1
offset = 0
compressed_size = {length}
uncompressed_size = {length}
keys = ["project://assets/cube.acaciadata"]
"#,
        type_name = <Mesh as Asset>::TYPE_NAME,
        length = bytes.len(),
    );
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(MeshLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the catalog parses"));
    server.load_from_bytes::<Mesh>(id, &bytes);
    id
}

fn spawn_draw_app(
    gpu: &GpuDevice,
    effect: &ParticleEffect,
    backend: ParticleBackend,
    transform: WorldTransform3D,
    with_mesh: bool,
) -> (acacia_app::App, acacia_render::FrameTarget, acacia_ecs::Entity, AssetId) {
    let (mut app, target, _) = bare_vfx_app(gpu);
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    let mut effect = effect.clone();
    if with_mesh {
        let mesh = load_cube_mesh(&mut app);
        acacia_vfx::engine::effect::render_mut(&mut effect).mesh = MeshRef::new(mesh);
    }
    let id = load_effect(&mut app, &effect);
    app.world.resource_mut::<AssetServer>().process_dependencies();
    let emitter = app.world.spawn();
    match backend {
        ParticleBackend::Cpu => {
            let system = CpuParticleSystem3D::from_ref(AssetRef::new(id)).with_seed(super::SEED);
            app.world.add_component(emitter, system);
        }
        _ => {
            let system = GpuParticleSystem3D::from_ref(AssetRef::new(id)).with_seed(super::SEED);
            app.world.add_component(emitter, system);
        }
    }
    app.world.add_component(emitter, transform);
    (app, target, emitter, id)
}

fn step_draw(app: &mut acacia_app::App, target: &acacia_render::FrameTarget, gpu: &GpuDevice) -> Vec<u8> {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(super::DT);
    render(app, target, gpu)
}

fn emit_particle(
    app: &mut acacia_app::App,
    emitter: acacia_ecs::Entity,
    backend: ParticleBackend,
    count: u32,
    params: ParticleEmitParams3D,
) {
    match backend {
        ParticleBackend::Cpu => {
            app.world
                .get_component_mut::<CpuParticleSystem3D>(emitter)
                .unwrap()
                .emit_with(count, params)
                .unwrap();
        }
        _ => {
            app.world
                .get_component_mut::<GpuParticleSystem3D>(emitter)
                .unwrap()
                .emit_with(count, params)
                .unwrap();
        }
    }
}

fn assert_pixels_match(label: &str, cpu: &[u8], gpu: &[u8]) {
    assert_eq!(cpu.len(), gpu.len());
    let mut non_background = 0usize;
    let (cpu_px, _) = cpu.as_chunks::<4>();
    let (gpu_px, _) = gpu.as_chunks::<4>();
    for (idx, (&c, &g)) in cpu_px.iter().zip(gpu_px).enumerate() {
        if !Pixel::Reddish.matches(c) {
            non_background += 1;
        }
        for ch in 0..4 {
            assert!(
                c[ch].abs_diff(g[ch]) <= 2,
                "{label} pixel {idx} channel {ch}: CPU {c:?} != GPU {g:?}"
            );
        }
    }
    assert!(non_background > 0, "{label}: nothing drew outside clear color");
}

#[test]
fn a_gpu_emitter_draws_its_billboards_into_the_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _) = bare_vfx_app(&gpu);
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 8;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::World;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    let id = load_effect(&mut app, &effect);
    let emitter = app.world.spawn();
    app.world
        .add_component(emitter, GpuParticleSystem3D::from_ref(AssetRef::new(id)));
    app.world.add_component(emitter, WorldTransform3D::default());

    for _ in 0..2 {
        step_draw(&mut app, &target, &gpu);
    }
    app.world
        .get_component_mut::<GpuParticleSystem3D>(emitter)
        .unwrap()
        .emit_with(
            1,
            ParticleEmitParams3D::new()
                .with_position(Vector3::new(0.0, 0.0, 5.0))
                .with_velocity(Vector3::ZERO)
                .with_size(2.0)
                .with_color(Vector4::ONE),
        )
        .unwrap();
    for step in 0..3 {
        let pixels = step_draw(&mut app, &target, &gpu);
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

#[test]
fn cpu_and_gpu_billboards_and_stretched_billboards_draw_the_same_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (label, mode) in [
        ("billboard", RenderMode::Billboard),
        ("stretched", RenderMode::StretchedBillboard),
    ] {
        let mut effect = ParticleEffect::default();
        acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 8;
        acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::World;
        acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
        acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
        acacia_vfx::engine::effect::render_mut(&mut effect).mode = mode;
        acacia_vfx::engine::effect::render_mut(&mut effect).stretch.length_scale = 2.0;
        acacia_vfx::engine::effect::render_mut(&mut effect)
            .stretch
            .velocity_scale = 1.5;

        let render_backend = |backend| {
            let (mut app, target, emitter, _) =
                spawn_draw_app(&gpu, &effect, backend, WorldTransform3D::default(), false);
            for _ in 0..2 {
                step_draw(&mut app, &target, &gpu);
            }
            emit_particle(
                &mut app,
                emitter,
                backend,
                1,
                ParticleEmitParams3D::new()
                    .with_position(Vector3::new(0.0, 0.0, 5.0))
                    .with_velocity(Vector3::new(1.5, 0.5, 0.0))
                    .with_size(1.5)
                    .with_rotation(Quat::from_euler(EulerRot::YXZ, 0.4, 0.5, -0.3).to_script())
                    .with_angular_velocity(Vector3::new(0.5, 1.0, -0.75))
                    .with_color(Vector4::new(0.2, 0.9, 0.4, 1.0)),
            );
            let mut pixels = Vec::new();
            for _ in 0..3 {
                pixels = step_draw(&mut app, &target, &gpu);
            }
            pixels
        };

        let cpu = render_backend(ParticleBackend::Cpu);
        let gpu_px = render_backend(ParticleBackend::Gpu);
        assert_pixels_match(label, &cpu, &gpu_px);
    }
}

#[test]
fn cpu_and_gpu_meshes_draw_the_same_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 8;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    acacia_vfx::engine::effect::render_mut(&mut effect).mode = RenderMode::Mesh;

    let render_backend = |backend| {
        let (mut app, target, emitter, _) = spawn_draw_app(&gpu, &effect, backend, WorldTransform3D::default(), true);
        for _ in 0..2 {
            step_draw(&mut app, &target, &gpu);
        }
        emit_particle(
            &mut app,
            emitter,
            backend,
            1,
            ParticleEmitParams3D::new()
                .with_position(Vector3::new(0.0, 0.0, 5.0))
                .with_velocity(Vector3::ZERO)
                .with_size(2.0)
                .with_rotation(Quat::from_euler(EulerRot::YXZ, 0.6, -0.4, 0.25).to_script())
                .with_angular_velocity(Vector3::new(-0.75, 0.5, 1.0))
                .with_color(Vector4::new(0.3, 0.8, 1.0, 1.0)),
        );
        let mut pixels = Vec::new();
        for _ in 0..3 {
            pixels = step_draw(&mut app, &target, &gpu);
        }
        pixels
    };

    let cpu = render_backend(ParticleBackend::Cpu);
    let gpu_px = render_backend(ParticleBackend::Gpu);
    assert_pixels_match("mesh", &cpu, &gpu_px);
}

#[test]
fn cpu_and_gpu_trails_draw_the_same_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 8;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    acacia_vfx::engine::effect::render_mut(&mut effect).mode = RenderMode::Trail;
    acacia_vfx::engine::effect::render_mut(&mut effect).trail.lifetime = 0.4;
    acacia_vfx::engine::effect::render_mut(&mut effect).trail.width =
        ParticleValue::curve(Curve::from_pairs([(0.0, 1.5), (1.0, 0.25)]).unwrap());

    let render_backend = |backend| {
        let (mut app, target, emitter, _) = spawn_draw_app(&gpu, &effect, backend, WorldTransform3D::default(), false);
        for _ in 0..2 {
            step_draw(&mut app, &target, &gpu);
        }
        emit_particle(
            &mut app,
            emitter,
            backend,
            1,
            ParticleEmitParams3D::new()
                .with_position(Vector3::new(-1.5, -0.5, 5.0))
                .with_velocity(Vector3::new(6.0, 2.0, 0.0))
                .with_size(1.2)
                .with_color(Vector4::new(0.4, 1.0, 0.5, 1.0)),
        );
        let mut pixels = Vec::new();
        for _ in 0..6 {
            pixels = step_draw(&mut app, &target, &gpu);
        }
        pixels
    };

    let cpu = render_backend(ParticleBackend::Cpu);
    let gpu_px = render_backend(ParticleBackend::Gpu);
    assert_pixels_match("trail", &cpu, &gpu_px);
}

#[test]
fn cpu_and_gpu_sorted_and_local_emitters_draw_the_same_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 16;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::Local;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    acacia_vfx::engine::effect::render_mut(&mut effect).sort = SortMode::ByDistance;
    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(0.25, -0.25, 5.0))
        .with_local_rotation(Quat::from_rotation_y(0.35).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();

    let render_backend = |backend| {
        let (mut app, target, emitter, _) = spawn_draw_app(&gpu, &effect, backend, transform, false);
        for _ in 0..2 {
            step_draw(&mut app, &target, &gpu);
        }
        // Spawn nearer-to-camera blue after farther green so sorted draw
        // order keeps green behind blue cleanly despite blend over clear.
        emit_particle(
            &mut app,
            emitter,
            backend,
            1,
            ParticleEmitParams3D::new()
                .with_position(Vector3::new(0.0, 0.0, 6.0))
                .with_velocity(Vector3::ZERO)
                .with_size(2.5)
                .with_color(Vector4::new(0.0, 1.0, 0.0, 1.0)),
        );
        emit_particle(
            &mut app,
            emitter,
            backend,
            1,
            ParticleEmitParams3D::new()
                .with_position(Vector3::new(0.25, -0.25, 4.5))
                .with_velocity(Vector3::ZERO)
                .with_size(1.6)
                .with_color(Vector4::new(0.0, 0.3, 1.0, 1.0)),
        );
        let mut pixels = Vec::new();
        for _ in 0..3 {
            pixels = step_draw(&mut app, &target, &gpu);
        }
        pixels
    };

    let cpu = render_backend(ParticleBackend::Cpu);
    let gpu_px = render_backend(ParticleBackend::Gpu);
    assert_pixels_match("sorted_local", &cpu, &gpu_px);
    assert!(
        !Pixel::Reddish.matches(pixel(&cpu, 32)),
        "middle pixel draws the sorted local particle, got {:?}",
        pixel(&cpu, 32)
    );
}
