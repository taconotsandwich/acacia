//! Plain 3D-only particle scene builder for `particle_draw_prep`.

use acacia_core::engine::ToGlam;
use std::f32::consts::FRAC_PI_3;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use acacia_app::{App, DefaultPlugins, FrameExecution, Time};
use acacia_core::{AssetId, AssetRef, ShaderBackend, Vector2};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::AssetServer;
use acacia_material::{LitPlugin, PbrPlugin, UnlitPlugin};
use acacia_particles3d::{CpuParticleSystem3D, ParticlePlugin3D, ParticleRenderPlugin3D};
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderTargetSettings, ScreenSize,
};
use acacia_render3d::{Camera3D, CameraLens, ProjectionType, RenderPlugin3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::build_shader_library;
use acacia_shader_groups::CrateRegistry;
use acacia_vfx::{EmitterShapeDesc, ParticleEffect, ParticleValue, RenderMode, SimulationSpace, SortMode};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

const REGISTRIES: [CrateRegistry; 7] = [
    ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
    ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
    ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
    ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
    ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
    ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
    ("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS),
];

/// The particles an indie, an AA or an AAA game draws at once: its CPU
/// emitters and the particles each holds. Trails hold a quarter as many.
#[derive(Clone, Copy)]
pub(crate) struct ParticleScale {
    pub(crate) emitters: u32,
    pub(crate) particles: u32,
}

pub(crate) const PARTICLES_INDIE: ParticleScale = ParticleScale {
    emitters: 8,
    particles: 256,
};
pub(crate) const PARTICLES_AA: ParticleScale = ParticleScale {
    emitters: 32,
    particles: 1024,
};
/// Just under the default global budget of 100,000 particles.
pub(crate) const PARTICLES_AAA: ParticleScale = ParticleScale {
    emitters: 64,
    particles: 1536,
};

/// Seconds a particle lives. The emitters spawn at the rate that keeps them
/// full.
const PARTICLE_LIFETIME: f32 = 2.0;
/// The fixed step that fills the particle scenes, so every run draws the
/// same particles.
const PARTICLE_STEP: f32 = 1.0 / 30.0;

fn shaders(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    static LIBRARY: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(LIBRARY.get_or_init(|| {
        if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
            let directory =
                PathBuf::from(std::env::var_os("ACACIA_BENCH_FIXTURE").expect("prepared particle draw prep fixtures"));
            assert_eq!(
                std::fs::read_to_string(directory.join("backend")).unwrap(),
                backend(gpu).name(),
                "prepared render backend changed"
            );
            Arc::new(ShaderLibrary::decode(&std::fs::read(directory.join("shaders.acsl")).unwrap()).unwrap())
        } else {
            Arc::new(build_shader_library(&REGISTRIES, &[backend(gpu)]).unwrap())
        }
    }))
}

fn backend(gpu: &GpuDevice) -> ShaderBackend {
    match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported particle draw prep backend: {backend:?}"),
    }
}

pub(crate) fn prepare(destination: &Path) {
    assert!(std::env::var_os("ACACIA_BENCH_RUN").is_none());
    let gpu = GpuDevice::new(None).expect("prepare particle draw prep backend");
    let library = build_shader_library(&REGISTRIES, &[backend(&gpu)]).unwrap();
    std::fs::create_dir_all(destination).unwrap();
    std::fs::write(destination.join("shaders.acsl"), library.encode().unwrap()).unwrap();
    std::fs::write(destination.join("backend"), backend(&gpu).name()).unwrap();
}

/// A 3D-only app drawing to a 1920x1080 target at one sample per pixel, with
/// a Camera3D and only the 3D/particle plugins the particle scene needs.
fn base_3d_app(gpu: &GpuDevice, target: FrameTargetDescriptor) -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders(gpu)));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    // After the render core inserts the default settings, before the plugins
    // that build their pipelines at the sample count they name.
    app.add_resource(RenderTargetSettings {
        sample_count: 1,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    app.add_resource(ScreenSize::new(WIDTH, HEIGHT));
    // A temporal resolve would add a pass the particle scene does not use.
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let target = target.create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0))
            .with_projection_type(ProjectionType::Perspective)
            .with_aspect(1.0)
            .unwrap()
            .with_lens(
                CameraLens::default()
                    .with_field_of_view(FRAC_PI_3)
                    .with_near_clip(0.1)
                    .with_far_clip(1000.0),
            )
            .unwrap(),
    );
    app.world.add_component(camera, WorldTransform3D::default());
    app
}

/// A looping spray of `particles` from a unit sphere: sorted billboards, or
/// unsorted half-second trails.
fn particle_effect(particles: u32, trail: bool) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = particles;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::World;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time =
        ParticleValue::constant(particles as f32 / PARTICLE_LIFETIME);
    *acacia_vfx::engine::effect::shape_mut(&mut effect) = EmitterShapeDesc::Sphere { radius: 1.0 };
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(PARTICLE_LIFETIME);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(1.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(0.3);
    if trail {
        acacia_vfx::engine::effect::render_mut(&mut effect).mode = RenderMode::Trail;
        acacia_vfx::engine::effect::render_mut(&mut effect).trail.lifetime = 0.5;
    } else {
        acacia_vfx::engine::effect::render_mut(&mut effect).sort = SortMode::ByDistance;
    }
    effect
}

/// 3D-only app with `scale`'s CPU emitters on a grid 25 units in front of
/// the camera, drawing sorted billboards or, with `trail`, trails. Returns
/// once every emitter is full, its buffers exist, and its draw pipelines are
/// compiled.
pub(crate) fn particle_scene(gpu: &GpuDevice, scale: ParticleScale, trail: bool) -> App {
    let mut app = base_3d_app(
        gpu,
        FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_debug_readback(),
    );
    app.add_plugin(ParticlePlugin3D);
    app.add_plugin(ParticleRenderPlugin3D);
    let particles = if trail { scale.particles / 4 } else { scale.particles };
    let effect = acacia_binary::to_value(particle_effect(particles, trail)).expect("the effect serializes");
    let id = AssetId::new();
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(
            id,
            &acacia_binary::binary_value::encode(&effect).expect("the effect encodes"),
        );
    let side = (scale.emitters as f32).sqrt().ceil() as u32;
    let spacing = 24.0 / side as f32;
    let emitters: Vec<Entity> = (0..scale.emitters)
        .map(|index| {
            let emitter = CpuParticleSystem3D::from_ref(AssetRef::new(id)).with_seed(u64::from(index));
            let cell = Vector2::new((index % side) as f32, (index / side) as f32).to_glam() + 0.5;
            let entity = app.world.spawn();
            app.world.add_component(entity, emitter);
            app.world.add_component(
                entity,
                acacia_ecs::engine::world_transform_3d(
                    (cell * spacing - 12.0).extend(25.0),
                    acacia_core::Quaternion::IDENTITY.to_glam(),
                    acacia_core::Vector3::ONE.to_glam(),
                ),
            );
            entity
        })
        .collect();
    let steps = (PARTICLE_LIFETIME / PARTICLE_STEP) as usize + 15;
    for _ in 0..steps {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(PARTICLE_STEP);
        app.run_frame(FrameExecution::UpdateOnly);
    }
    let live: u32 = emitters
        .iter()
        .map(|&entity| {
            app.world
                .get_component::<CpuParticleSystem3D>(entity)
                .expect("the emitter exists")
                .particle_count()
        })
        .sum();
    assert!(
        live >= scale.emitters * particles * 9 / 10,
        "the particle scene must fill its emitters, holds {live}"
    );
    // The first draws create the buffers the later frames reuse; benchmarks
    // warm the draw pipelines so `vfx_billboard` never times an unbuilt pass.
    gpu.pipeline_cache().warmup(|| {
        for _ in 0..2 {
            app.run_frame(FrameExecution::RenderOnly);
            gpu.poll_wait().expect("the particle draw completes");
        }
    });
    app.world
        .resource::<FrameTarget>()
        .render_result()
        .expect("the particle scene draws");
    app
}
