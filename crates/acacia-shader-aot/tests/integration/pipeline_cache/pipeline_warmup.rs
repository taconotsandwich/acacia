use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, TextureStore, api};
use acacia_gpu_test_support::{gpu_or_skip, gpu_test_graphics_config};
use acacia_material::material::ForwardPipelineLayouts;
use acacia_material::{
    MaterialStore, PbrMaterial, PbrPass, PbrPipelineRes, PbrVariantKey, ScenePipelineWarmup,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::ExposureMode;
use acacia_render::{CameraClearMode, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::{Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::ShaderVariantCache;
use glam::Vec3;

use super::Fixture;
use crate::render2d_frame::loaded;

const BASE_VARIANT: PbrVariantKey = PbrVariantKey {
    pass: PbrPass::GBuffer,
    crossfade: false,
    double_sided: false,
    instances: false,
};

#[test]
fn constructing_pbr_requests_does_not_build_native_pipelines() {
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())) else {
        return;
    };
    let mut fixture = Fixture::new(&gpu);
    let layouts = ForwardPipelineLayouts {
        camera_bg_layout: fixture.init.pbr_pipeline.camera_bg_layout,
        media_camera_bg_layout: fixture.init.pbr_pipeline.media_camera_bg_layout,
        lighting: fixture.init.pbr_pipeline.lighting,
        model_bg_layout: fixture.init.model_bg_layout,
    };
    let before = gpu.pipeline_cache().statistics();
    let pipelines = PbrPipelineRes::new(
        &gpu,
        &fixture.shaders,
        &mut fixture.groups,
        layouts,
        &RenderTargetSettings {
            hdr_format: api::TextureFormat::Rgba8Unorm,
            ..Default::default()
        },
    )
    .expect("construct PBR requests with the fixture's layouts");
    let after = gpu.pipeline_cache().statistics();
    assert_eq!(after.render_builds, before.render_builds);
    assert_eq!(after.compute_builds, before.compute_builds);

    pipelines
        .lookup(BASE_VARIANT)
        .expect("resolve a PBR request");
    assert_eq!(
        gpu.pipeline_cache().statistics().render_builds,
        before.render_builds + 1,
        "the first lookup builds exactly one native pipeline"
    );
    assert!(gpu.pipeline_cache().statistics().live_shader_modules > 0);
    drop(pipelines);
    drop(fixture);
    assert_eq!(
        gpu.pipeline_cache().statistics().live_shader_modules,
        0,
        "the device cache must not keep unused shader modules alive"
    );
}

#[test]
fn pbr_requests_share_native_pipelines_across_resource_initializations() {
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())) else {
        return;
    };
    let first = Fixture::new(&gpu);
    let second = Fixture::new(&gpu);
    let before = gpu.pipeline_cache().statistics();
    let baseline = std::thread::scope(|scope| {
        let left = scope.spawn(|| first.init.pbr_pipeline.lookup(BASE_VARIANT).unwrap());
        let right = scope.spawn(|| second.init.pbr_pipeline.lookup(BASE_VARIANT).unwrap());
        let baseline = left.join().unwrap();
        assert_eq!(
            right.join().unwrap(),
            baseline,
            "concurrent requests coalesce"
        );
        baseline
    });
    assert_eq!(
        second.init.pbr_pipeline.lookup(BASE_VARIANT).unwrap(),
        baseline,
        "equivalent independently created layouts share the native pipeline"
    );
    assert_eq!(
        gpu.pipeline_cache().statistics().render_builds,
        before.render_builds + 1
    );

    let variants = [
        PbrVariantKey {
            crossfade: true,
            ..BASE_VARIANT
        },
        PbrVariantKey {
            double_sided: true,
            ..BASE_VARIANT
        },
        PbrVariantKey {
            instances: true,
            ..BASE_VARIANT
        },
        PbrVariantKey {
            pass: PbrPass::ForwardOpaque,
            ..BASE_VARIANT
        },
    ];
    let mut distinct = vec![baseline];
    for (index, variant) in variants.into_iter().enumerate() {
        let pipeline = first.init.pbr_pipeline.lookup(variant).unwrap();
        assert!(
            !distinct.contains(&pipeline),
            "variant {variant:?} must have its own native pipeline"
        );
        assert_eq!(second.init.pbr_pipeline.lookup(variant).unwrap(), pipeline);
        distinct.push(pipeline);
        assert_eq!(
            gpu.pipeline_cache().statistics().render_builds,
            before.render_builds + index as u64 + 2,
            "each new variant builds once across both resources"
        );
    }

    let retargeted = second
        .init
        .pbr_pipeline
        .retargeted(
            &gpu,
            &second.shaders,
            &second.groups,
            &RenderTargetSettings::default(),
        )
        .unwrap();
    assert_eq!(
        gpu.pipeline_cache().statistics().render_builds,
        before.render_builds + 5,
        "retargeting records requests without compiling them"
    );
    let target_variant = PbrVariantKey {
        pass: PbrPass::ForwardOpaque,
        ..BASE_VARIANT
    };
    let hdr_pipeline = retargeted.lookup(target_variant).unwrap();
    assert!(
        !distinct.contains(&hdr_pipeline),
        "a different HDR attachment format cannot reuse the old pipeline"
    );
    assert_eq!(retargeted.lookup(target_variant).unwrap(), hdr_pipeline);
    let after = gpu.pipeline_cache().statistics();
    assert_eq!(after.render_builds, before.render_builds + 6);
    assert_eq!(after.compute_builds, before.compute_builds);
}

#[test]
fn warming_a_pbr_scene_prepares_its_first_rendered_frames() {
    const SIZE: u32 = 32;
    let started = std::time::Instant::now();
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())) else {
        return;
    };
    let gpu = gpu.with_pipeline_waiting(false);
    let shaders = super::shader_library(&gpu);
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    #[cfg(feature = "gpu-timings")]
    {
        app.add_plugin(acacia_app::ProfilerPlugin);
        app.world
            .resource_mut::<acacia_app::ProfilerConfigRes>()
            .0
            .enabled = true;
        app.world
            .resource_mut::<acacia_app::ProfilerConfigRes>()
            .0
            .gpu_profiling = true;
        app.update();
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
    acacia_material::warm_scene(&mut app.world).expect("warm the scene before its first frame");
    let warmed = gpu.pipeline_cache().statistics();
    let warm_seconds = app
        .world
        .resource::<ScenePipelineWarmup>()
        .elapsed
        .as_secs_f64();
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

    let mut frame_ms = Vec::new();
    let mut first_frame_seconds = 0.0;
    for frame in 0..2 {
        let frame_start = std::time::Instant::now();
        let pending_before = acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread();
        app.run_frame(FrameExecution::UpdateAndRender);
        assert_eq!(
            acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread(),
            pending_before,
            "a warmed frame must not skip a draw for a pending pipeline"
        );
        target.render_result().expect("the warmed scene renders");
        frame_ms.push(frame_start.elapsed().as_secs_f64() * 1000.0);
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
            first_frame_seconds = started.elapsed().as_secs_f64();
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
    let miss_start = std::time::Instant::now();
    app.run_frame(FrameExecution::UpdateAndRender);
    target
        .render_result()
        .expect("a cold variant renders through first-use creation");
    let missed = gpu.pipeline_cache().statistics();
    assert!(
        missed.draw_misses > warmed.draw_misses,
        "the late variant is queued without waiting"
    );
    frame_ms.push(miss_start.elapsed().as_secs_f64() * 1000.0);
    acacia_material::warm_scene(&mut app.world).expect("wait for the missed scene variants");
    let ready = gpu.pipeline_cache().statistics();
    assert_eq!(ready.render_builds, warmed.render_builds + 2);
    assert_eq!(ready.queued, 0);
    for _ in 0..4 {
        app.run_frame(FrameExecution::UpdateAndRender);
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
    let frames = &app.world.resource::<acacia_app::ProfilerStateRes>().0;
    #[cfg(feature = "gpu-timings")]
    let timings: Vec<_> = frames
        .frames()
        .iter()
        .map(|frame| {
            serde_json::json!({
                "cpu_us": frame.total_us,
                "gpu_us": frame.gpu_passes.iter().map(|pass| pass.duration_us).sum::<f64>(),
                "gpu_passes": frame.gpu_passes.len(),
            })
        })
        .collect();
    #[cfg(not(feature = "gpu-timings"))]
    let timings: Vec<serde_json::Value> = Vec::new();
    println!(
        "pipeline_scene_metrics={}",
        serde_json::json!({
            "warm_seconds": warm_seconds,
            "warm_pipelines": warmed.render_builds + warmed.compute_builds - before.render_builds - before.compute_builds,
            "first_frame_seconds": first_frame_seconds,
            "cpu_frame_ms": frame_ms,
            "misses": missed.draw_misses - warmed.draw_misses,
            "miss_stall_ns": missed.draw_stall_nanoseconds - warmed.draw_stall_nanoseconds,
            "compile_ns": missed.compile_nanoseconds,
            "hits": missed.hits,
            "native_builds": missed.render_builds + missed.compute_builds,
            "profiler": timings,
        })
    );
}
