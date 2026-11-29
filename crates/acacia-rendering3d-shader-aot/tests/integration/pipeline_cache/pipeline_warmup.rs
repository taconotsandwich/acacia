use crate::render3d_bindings::render3d::fixture::{Fixture, shader_library};
use acacia_gpu::{GpuDevice, api};
use acacia_gpu_test_support::{gpu_or_skip, gpu_test_graphics_config};
use acacia_material::material::ForwardPipelineLayouts;
use acacia_material::{PbrPass, PbrPipelineRes, PbrVariantKey};
use acacia_render::RenderTargetSettings;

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
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())) else {
        return;
    };
    let counts =
        super::workload::exercise(&gpu, shader_library(&gpu), false, |event| match event {
            super::workload::SceneEvent::Begin(phase) | super::workload::SceneEvent::End(phase) => {
                std::hint::black_box(phase);
            }
            #[cfg(feature = "gpu-timings")]
            super::workload::SceneEvent::GpuFrame { phase, nanoseconds } => {
                std::hint::black_box((phase, nanoseconds));
            }
            super::workload::SceneEvent::FirstFrame => {}
        });
    std::hint::black_box((
        counts.warm_elapsed,
        counts.warm_pipelines,
        counts.misses,
        counts.miss_stall_nanoseconds,
        counts.compile_nanoseconds,
        counts.hits,
        counts.native_builds,
        counts.dropped_gpu_frames,
    ));
}
