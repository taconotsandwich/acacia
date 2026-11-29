use std::{path::Path, sync::Arc, time::Duration};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{Asset, AssetId};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, PbrMaterial, ScenePipelineWarmup};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::ExposureMode;
use acacia_render::{CameraClearMode, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::{Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use acacia_shader_groups::CrateRegistry;
use glam::Vec3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenePhase {
    Warm,
    Frame,
    MissFrame,
    RecoveryFrame,
}

pub enum SceneEvent {
    Begin(ScenePhase),
    End(ScenePhase),
    FirstFrame,
    GpuFrame { phase: ScenePhase, nanoseconds: f64 },
}

pub struct SceneCounts {
    pub warm_elapsed: Duration,
    pub warm_pipelines: u64,
    pub misses: u64,
    pub miss_stall_nanoseconds: u128,
    pub compile_nanoseconds: u128,
    pub hits: u64,
    pub native_builds: u64,
    pub dropped_gpu_frames: u64,
}

pub const REGISTRIES: &[CrateRegistry] = &[
    (
        "acacia-material",
        acacia_material::shader_registry::SHADER_VARIANT_SETS,
    ),
    (
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-render3d",
        acacia_render3d::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-render",
        acacia_render::shader_registry::VARIANT_SETS,
    ),
    (
        "acacia-post",
        acacia_post::shader_registry::SHARED_VARIANT_SETS,
    ),
    (
        "acacia-post/post3d",
        acacia_post::shader_registry::POST3D_VARIANT_SETS,
    ),
    ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
];

fn backend(gpu: &GpuDevice) -> ShaderBackend {
    match gpu.backend().id {
        acacia_gpu::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_gpu::BackendId::METAL => ShaderBackend::Metal,
        acacia_gpu::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported pipeline warmup backend: {backend:?}"),
    }
}

pub fn prepare(destination: &Path) -> Result<(), String> {
    if !destination.is_absolute() || destination.exists() {
        return Err("pipeline warmup preparation requires a fresh absolute directory".into());
    }
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .map_err(|error| error.to_string())?;
    let backend = backend(&gpu);
    let shaders =
        build_shader_library(REGISTRIES, &[backend]).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    std::fs::write(
        destination.join("shaders.acsl"),
        shaders.encode().map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    std::fs::write(destination.join("backend"), backend.name()).map_err(|error| error.to_string())
}

pub fn load(destination: &Path, gpu: &GpuDevice) -> Result<Arc<ShaderLibrary>, String> {
    let expected =
        std::fs::read_to_string(destination.join("backend")).map_err(|error| error.to_string())?;
    if expected != backend(gpu).name() {
        return Err("prepared pipeline warmup backend changed".into());
    }
    ShaderLibrary::decode(
        &std::fs::read(destination.join("shaders.acsl")).map_err(|error| error.to_string())?,
    )
    .map(Arc::new)
    .map_err(|error| error.to_string())
}

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(value);
    handle
}

pub fn exercise(
    gpu: &GpuDevice,
    shaders: Arc<ShaderLibrary>,
    timestamps: bool,
    mut observed: impl FnMut(SceneEvent),
) -> SceneCounts {
    const SIZE: u32 = 32;
    let gpu = gpu.clone().with_pipeline_waiting(false);
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    if timestamps {
        #[cfg(feature = "gpu-timings")]
        app.add_resource(acacia_render::GpuProfiler::new(&gpu).expect("GPU timestamps required"));
        #[cfg(not(feature = "gpu-timings"))]
        panic!("GPU measurements require the gpu-timings feature");
    }
    app.add_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    app.add_resource(RenderTargetSettings::default());
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.add_plugin(acacia_material::PbrPlugin);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .create(&gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            exposure: ExposureSettings {
                mode: Some(ExposureMode::Fixed),
                ev100: 0.0,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    app.world
        .add_component(camera, GlobalTransform3D::default());
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial {
            base_color: [0.0, 0.0, 0.0, 1.0],
            emissive_color: [1.0, 0.0, 0.0],
            emissive_strength: 4.0,
            ..Default::default()
        },
    );
    let cube = app.world.spawn();
    app.world.add_component(
        cube,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        cube,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        cube,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 4.0),
            scale: Vec3::splat(2.0),
            ..Default::default()
        },
    );

    let before = gpu.pipeline_cache().statistics();
    observed(SceneEvent::Begin(ScenePhase::Warm));
    acacia_material::warm_scene(&mut app.world).expect("warm the scene before its first frame");
    observed(SceneEvent::End(ScenePhase::Warm));
    let warmed = gpu.pipeline_cache().statistics();
    let warm_elapsed = app.world.resource::<ScenePipelineWarmup>().elapsed;
    assert!(warmed.render_builds > before.render_builds);
    assert_eq!(
        app.world
            .resource::<ScenePipelineWarmup>()
            .pipelines_created,
        warmed.render_builds + warmed.compute_builds - before.render_builds - before.compute_builds
    );
    acacia_material::warm_scene(&mut app.world).expect("repeated scene warm-up succeeds");
    assert_eq!(
        app.world
            .resource::<ScenePipelineWarmup>()
            .pipelines_created,
        0,
        "repeated scene warm-up reuses its compiled pipelines"
    );

    for frame in 0..2 {
        observed(SceneEvent::Begin(ScenePhase::Frame));
        let pending_before = acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread();
        app.run_frame(FrameExecution::UpdateAndRender);
        assert_eq!(
            acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread(),
            pending_before,
            "a warmed frame must not skip a draw for a pending pipeline"
        );
        target.render_result().expect("the warmed scene renders");
        observed(SceneEvent::End(ScenePhase::Frame));
        complete_gpu_frame(&mut app, &gpu, timestamps, ScenePhase::Frame, &mut observed);
        let rendered = gpu.pipeline_cache().statistics();
        assert_eq!(
            rendered.render_builds, warmed.render_builds,
            "frame {frame} must use the render pipelines built during warm-up"
        );
        assert_eq!(rendered.compute_builds, warmed.compute_builds);
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(target.texture).unwrap(),
            SIZE,
            SIZE,
        ));
        if frame == 0 {
            observed(SceneEvent::FirstFrame);
        }
        let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        let pixel = &pixels[center..center + 4];
        assert!(
            pixel[0] > 128
                && pixel[0] > pixel[1].saturating_add(32)
                && pixel[0] > pixel[2].saturating_add(32),
            "frame {frame}: the PBR emissive cube must render red, got {pixel:?}"
        );
    }

    let mut changed = false;
    app.schedule.add_exclusive_system_to_set(
        acacia_ecs::Phase::PreRender,
        "InjectPipelineMiss",
        move |world| {
            if !changed {
                world
                    .resource_mut::<MaterialStore>()
                    .get_mut::<PbrMaterial>(material)
                    .unwrap()
                    .double_sided = true;
                changed = true;
            }
        },
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "WarmMaterialPipelines",
        "InjectPipelineMiss",
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "InjectPipelineMiss",
        "CollectDrawLists",
    );
    observed(SceneEvent::Begin(ScenePhase::MissFrame));
    app.run_frame(FrameExecution::UpdateAndRender);
    target
        .render_result()
        .expect("a cold variant renders through first-use creation");
    let missed = gpu.pipeline_cache().statistics();
    assert!(
        missed.draw_misses > warmed.draw_misses,
        "the late variant is queued without waiting"
    );
    observed(SceneEvent::End(ScenePhase::MissFrame));
    complete_gpu_frame(
        &mut app,
        &gpu,
        timestamps,
        ScenePhase::MissFrame,
        &mut observed,
    );
    acacia_material::warm_scene(&mut app.world).expect("wait for the missed scene variants");
    let ready = gpu.pipeline_cache().statistics();
    assert_eq!(ready.render_builds, warmed.render_builds + 2);
    assert_eq!(ready.queued, 0);
    for _ in 0..4 {
        app.run_frame(FrameExecution::UpdateAndRender);
        complete_gpu_frame(
            &mut app,
            &gpu,
            timestamps,
            ScenePhase::RecoveryFrame,
            &mut observed,
        );
    }
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        app.world
            .resource::<TextureStore>()
            .texture(target.texture)
            .unwrap(),
        SIZE,
        SIZE,
    ));
    let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    assert!(
        pixels[center] > 128 && pixels[center] > pixels[center + 1].saturating_add(32),
        "the skipped geometry recovers once its pipeline is ready"
    );
    #[cfg(feature = "gpu-timings")]
    let dropped_gpu_frames = if timestamps {
        app.world
            .resource::<acacia_render::GpuProfiler>()
            .dropped_frames()
    } else {
        0
    };
    #[cfg(not(feature = "gpu-timings"))]
    let dropped_gpu_frames = 0;
    app.shutdown().expect("shut down the warmed scene");
    SceneCounts {
        warm_elapsed,
        warm_pipelines: warmed.render_builds + warmed.compute_builds
            - before.render_builds
            - before.compute_builds,
        misses: missed.draw_misses - warmed.draw_misses,
        miss_stall_nanoseconds: missed.draw_stall_nanoseconds - warmed.draw_stall_nanoseconds,
        compile_nanoseconds: missed.compile_nanoseconds,
        hits: missed.hits,
        native_builds: missed.render_builds + missed.compute_builds,
        dropped_gpu_frames,
    }
}
fn complete_gpu_frame(
    app: &mut App,
    gpu: &GpuDevice,
    timestamps: bool,
    phase: ScenePhase,
    observed: &mut impl FnMut(SceneEvent),
) {
    if !timestamps {
        return;
    }
    #[cfg(feature = "gpu-timings")]
    {
        gpu.poll_wait().expect("frame GPU work completes");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let frames = loop {
            let frames = app
                .world
                .resource_mut::<acacia_render::GpuProfiler>()
                .resolve(gpu)
                .expect("GPU timestamp readback succeeds");
            if !frames.is_empty() {
                break frames;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the frame GPU timestamps did not become available"
            );
            std::thread::yield_now();
        };
        let nanoseconds: f64 = frames
            .into_iter()
            .flat_map(|frame| frame.passes)
            .map(|pass| pass.duration_us * 1e3)
            .sum();
        assert!(
            nanoseconds > 0.0,
            "the timestamped passes must execute work"
        );
        observed(SceneEvent::GpuFrame { phase, nanoseconds });
    }
    #[cfg(not(feature = "gpu-timings"))]
    {
        let _ = (app, gpu, phase, observed);
        panic!("GPU measurements require the gpu-timings feature");
    }
}
