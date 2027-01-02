use acacia_core::engine::ToGlam;
use std::f32::consts::FRAC_PI_3;
use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_benchmark_support::Instructions;
use acacia_core::{AlphaMode, Asset, AssetId, Color, Vector2};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::Handle;
use acacia_material::{DrawLists, LitPlugin, MaterialStore, PbrPlugin, UnlitMaterial, UnlitPlugin};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::material::MaterialPropertyKind;
use acacia_render::{AcaciaRenderer, CameraClearMode, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::engine::{MaterialBindingLayouts, apply_set, check_set_uniform, property_check};
use acacia_render3d::{
    BillboardRenderer, Camera3D, CameraLens, MaterialId, MaterialOverrides, MeshFilter, MeshRenderer, ProjectionType,
    RenderPlugin3D, unlit_material_keys,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use criterion::{Criterion, measurement::Measurement};
use glam::{Quat, Vec2, Vec3};

#[path = "support/pipeline_warmup_setup.rs"]
mod setup;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 64;

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

/// What a scene draws: `count` billboards or cubes that share one material,
/// one in `overridden_every` with its own base color.
#[derive(Clone, Copy)]
struct Objects {
    billboards: bool,
    count: usize,
    overridden_every: Option<usize>,
}

/// Give `entity`, a renderer of `material`, its own base color.
fn override_base_color(app: &mut App, entity: Entity, material: MaterialId) {
    let (key, kind) = (unlit_material_keys::BASE_COLOR, MaterialPropertyKind::Color);
    let property = property_check(&app.world.resource::<MaterialBindingLayouts>(), material, key, kind)
        .expect("the unlit kind has a base color");
    let overrides = &mut *app
        .world
        .get_component_mut::<MaterialOverrides>(entity)
        .expect("a renderer carries its overrides");
    let color = [0.9, 0.3, 0.2, 0.5].map(f32::to_bits);
    let write = check_set_uniform(overrides, property, key, kind, color).expect("a finite color");
    apply_set(overrides, write);
}

fn setup_app(gpu: &GpuDevice, shaders: Arc<ShaderLibrary>, objects: Objects) -> (App, Entity) {
    let Objects { billboards, count, .. } = objects;
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    app.add_resource(RenderTargetSettings {
        sample_count: 1,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");

    let target =
        FrameTargetDescriptor::game_view(WIDTH, HEIGHT).create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target);

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK)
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

    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial::default()
            .with_base_color(Color::new(0.4, 0.7, 0.9, 0.5))
            .with_alpha_mode(AlphaMode::Blend),
    );
    let mesh = loaded(cube_mesh());
    let mut side = count.isqrt();
    if side * side < count {
        side += 1;
    }
    let spacing = 50.0 / side as f32;
    for index in 0..count {
        let cell = Vec2::new((index % side) as f32, (index / side) as f32);
        let centre = (cell + 0.5) * spacing - 25.0;
        let depth = 50.0 + (index % 16) as f32 * 0.25;
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(
                centre.extend(depth),
                Quat::IDENTITY,
                if billboards {
                    Vec3::ONE
                } else {
                    Vec3::splat(spacing * 0.8)
                },
            ),
        );
        if billboards {
            app.world.add_component(
                entity,
                BillboardRenderer::default()
                    .with_material(material.into())
                    .with_size(Vector2::splat(spacing * 0.8))
                    .unwrap(),
            );
        } else {
            app.world
                .add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh.clone()));
            app.world
                .add_component(entity, MeshRenderer::default().with_material(material.into()));
        }
        if objects.overridden_every.is_some_and(|every| index % every == 0) {
            override_base_color(&mut app, entity, material);
        }
    }

    app.run_frame(FrameExecution::UpdateAndRender);
    gpu.poll_wait().expect("warmup frame completes");
    (app, camera)
}

fn measure_orbit(
    b: &mut criterion::Bencher<'_, Instructions>,
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    objects: Objects,
) {
    let (mut app, camera) = setup_app(gpu, Arc::clone(shaders), objects);
    let pipelines_built = || {
        let statistics = gpu.pipeline_cache().statistics();
        (statistics.render_builds, statistics.compute_builds)
    };
    let warmed = pipelines_built();
    let mut frame = 0_u32;
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            frame = frame.wrapping_add(1);
            let angle = (frame as f32 * 0.01).sin() * 0.05;
            let elevation = (frame as f32 * 0.017).sin() * 0.5;
            let roll = (frame as f32 * 0.013).sin() * 0.05;
            let mut cam_transform = app
                .world
                .get_component_mut::<WorldTransform3D>(camera)
                .expect("bench camera");
            *cam_transform = acacia_ecs::engine::world_transform_3d(
                Vec3::new(-52.0 * angle.sin(), elevation, 52.0 * (1.0 - angle.cos())),
                Quat::from_rotation_y(angle) * Quat::from_rotation_z(roll),
                cam_transform.scale().to_glam(),
            );
            Instructions.start();
            app.run_frame(FrameExecution::UpdateAndRender);
            Instructions.end(());
            gpu.poll_wait().expect("frame submission completes");
            black_box(app.world.resource::<DrawLists>().transparent.len());
        }
        assert_eq!(pipelines_built(), warmed, "a counted frame built a pipeline");
        Duration::ZERO
    });
}

fn run(c: &mut Criterion<Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before material benchmarks run");
    black_box(samples.workload_seed("sample-3d-minimal").unwrap());
    let directory = PathBuf::from(
        env::var_os("ACACIA_BENCH_FIXTURE").expect("the registry must prepare the pipeline shader library"),
    );
    // A pipeline is ready in the frame that asks for it, so the warm-up frame
    // builds them all and none becomes ready during a counted one.
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .expect("initialize benchmark GPU")
        .with_pipeline_waiting(true);
    let shaders = setup::load(&directory, &gpu).expect("load prepared shader library");
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line(),
    );

    let shared = |billboards, count| Objects {
        billboards,
        count,
        overridden_every: None,
    };
    let mut group = c.benchmark_group("material-transparent-billboard-prep");
    group.sample_size(10);
    acacia_benchmark_support::criterion_case!(group, "material.transparent.orbit.256", |b| {
        measure_orbit(b, &gpu, &shaders, shared(false, 256));
    });
    acacia_benchmark_support::criterion_case!(group, "material.transparent.orbit.2000", |b| {
        measure_orbit(b, &gpu, &shaders, shared(false, 2_000));
    });
    acacia_benchmark_support::criterion_case!(group, "material.transparent.orbit.20000", |b| {
        measure_orbit(b, &gpu, &shaders, shared(false, 20_000));
    });
    acacia_benchmark_support::criterion_case!(group, "material.billboards.orbit.256", |b| {
        measure_orbit(b, &gpu, &shaders, shared(true, 256));
    });
    acacia_benchmark_support::criterion_case!(group, "material.billboards.orbit.2000", |b| {
        measure_orbit(b, &gpu, &shaders, shared(true, 2_000));
    });
    acacia_benchmark_support::criterion_case!(group, "material.billboards.orbit.20000", |b| {
        measure_orbit(b, &gpu, &shaders, shared(true, 20_000));
    });
    acacia_benchmark_support::criterion_case!(group, "material.billboards.orbit.2000.overridden-10", |b| {
        let objects = Objects {
            overridden_every: Some(10),
            ..shared(true, 2_000)
        };
        measure_orbit(b, &gpu, &shaders, objects);
    });
    group.finish();
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    if arguments.next().is_some_and(|argument| argument == "prepare") {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        if destination.exists() {
            fs::remove_dir_all(&destination).map_err(|error| error.to_string())?;
        }
        return setup::prepare(&destination);
    }
    let mut criterion = Criterion::default()
        .with_measurement(Instructions)
        .configure_from_args();
    run(&mut criterion);
    criterion.final_summary();
    Ok(())
}
