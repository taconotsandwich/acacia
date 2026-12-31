use crate::lighting_group::LightingLayouts;
use crate::material::ForwardPipelineLayouts;
use crate::pbr::{PbrMaterial, PbrPass, PbrPipelineRes, PbrVariantKey};
use crate::unlit::{UnlitMaterial, UnlitPipelineRes};
use acacia_core::AlphaMode;
use acacia_gpu::{BindGroupStore, GpuDevice, ShaderModuleStore};
use acacia_gpu_test_support::GpuTestHarness;
use acacia_shader::{ShaderLibrary, ShaderVariantCache, VariantKey};
use std::sync::Arc;

mod packages;

fn gpu() -> Option<GpuDevice> {
    static GPU: GpuTestHarness = GpuTestHarness::new();
    GPU.get_or_probe(|| {
        let gpu = GpuDevice::new_with_backend_factory(
            None,
            &acacia_gpu_test_support::gpu_test_graphics_config(),
            "wgpu",
            Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
        )?;
        acacia_gpu_test_support::validate_gpu_test_adapter(gpu)
    })
}

fn layout(
    gpu: &GpuDevice,
    groups: &mut BindGroupStore,
    entries: &[acacia_rhi::BindGroupLayoutEntry],
) -> acacia_gpu::GpuBindGroupLayoutId {
    groups.create_layout(
        gpu,
        &acacia_rhi::BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("surface fixture"),
    )
}

fn layouts(gpu: &GpuDevice, groups: &mut BindGroupStore) -> ForwardPipelineLayouts {
    let empty = layout(gpu, groups, &[]);
    ForwardPipelineLayouts {
        camera_bg_layout: empty,
        media_camera_bg_layout: empty,
        model_bg_layout: empty,
        lighting: LightingLayouts {
            lights: empty,
            unshadowed: empty,
            unshadowed_reflections: empty,
            unshadowed_cookies: empty,
            unshadowed_cookies_reflections: empty,
            shadowed: None,
            shadowed_reflections: None,
            shadowed_cookies: None,
            shadowed_cookies_reflections: None,
        },
    }
}

fn other_material_layout(gpu: &GpuDevice, groups: &mut BindGroupStore) -> acacia_gpu::GpuBindGroupLayoutId {
    layout(
        gpu,
        groups,
        &[acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    )
}

#[test]
fn pbr_programs_share_instances_and_isolate_generations_and_layouts() {
    let Some(gpu) = gpu() else {
        return;
    };
    let library = packages::library(10);
    let mut groups = BindGroupStore::new();
    let layouts = layouts(&gpu, &mut groups);
    let res = PbrPipelineRes::new(&gpu, &library, &mut groups, layouts, &Default::default()).unwrap();
    let material = layout(&gpu, &mut groups, &[]);
    let first = res.program(&library, &groups, "pbr_a", material, 0).unwrap();
    let other = res.program(&library, &groups, "pbr_b", material, 0).unwrap();
    let key = PbrVariantKey {
        pass: PbrPass::GBuffer,
        crossfade: false,
        double_sided: false,
    };
    let pipeline = first.lookup(key).unwrap();
    let unaffected = other.lookup(key).unwrap();
    assert_ne!(pipeline, unaffected);
    for cutoff in [0.25, 0.75] {
        let instance = PbrMaterial {
            alpha_mode: AlphaMode::Cutoff(cutoff),
            ..Default::default()
        };
        let selected = res.program(&library, &groups, "pbr_a", material, 0).unwrap();
        assert!(Arc::ptr_eq(&first, &selected));
        assert_eq!(
            selected
                .lookup(PbrVariantKey {
                    double_sided: instance.double_sided,
                    ..key
                })
                .unwrap(),
            pipeline
        );
    }
    let builtin = res
        .program(&library, &groups, "pbr_gbuffer", res.material_bg_layout, 10)
        .unwrap();
    assert_eq!(res.builtin().lookup(key).unwrap(), builtin.lookup(key).unwrap());
    for pass in [
        PbrPass::GBuffer,
        PbrPass::DepthNormal,
        PbrPass::ForwardOpaque,
        PbrPass::Transparent,
        PbrPass::ForwardTransmissive,
    ] {
        let request = PbrVariantKey { pass, ..key };
        assert_ne!(first.lookup(request).unwrap(), other.lookup(request).unwrap());
    }
    let different_layout = other_material_layout(&gpu, &mut groups);
    assert_ne!(
        res.program(&library, &groups, "pbr_a", different_layout, 0)
            .unwrap()
            .lookup(key)
            .unwrap(),
        pipeline
    );
    let mut variants = ShaderVariantCache::new(library.clone());
    let mut modules = ShaderModuleStore::new();
    variants
        .get_or_create(&VariantKey::new("pbr_a", Default::default()), &gpu, &mut modules)
        .unwrap();
    let updated = packages::library(20);
    variants.replace_library(updated.clone(), Some(&mut modules), Some(&mut gpu.pipeline_cache()));
    assert_ne!(
        first.lookup(key).unwrap(),
        pipeline,
        "invalidation retires the old PBR pipeline"
    );
    assert_eq!(other.lookup(key).unwrap(), unaffected);
    let replacement = res.program(&updated, &groups, "pbr_a", material, 0).unwrap();
    assert!(!Arc::ptr_eq(&first, &replacement));
    assert_ne!(replacement.lookup(key).unwrap(), pipeline);
    assert!(Arc::ptr_eq(
        &other,
        &res.program(&updated, &groups, "pbr_b", material, 0).unwrap()
    ));
    assert_eq!(other.lookup(key).unwrap(), unaffected);
    assert_eq!(res.builtin().lookup(key).unwrap(), builtin.lookup(key).unwrap());
}

#[test]
fn unlit_programs_share_instances_and_isolate_generations_layouts_and_targets() {
    let Some(gpu) = gpu() else {
        return;
    };
    let library = packages::library(30);
    let mut groups = BindGroupStore::new();
    let layouts = layouts(&gpu, &mut groups);
    let res = UnlitPipelineRes::new(
        &gpu,
        &library,
        &mut groups,
        [layouts.camera_bg_layout, layouts.media_camera_bg_layout],
        layouts.model_bg_layout,
        &Default::default(),
    )
    .unwrap();
    let material = layout(&gpu, &mut groups, &[]);
    let first = res.program(&library, &groups, "unlit_a", material).unwrap();
    let other = res.program(&library, &groups, "unlit_b", material).unwrap();
    let pipeline = first.pipeline_for(AlphaMode::Opaque, false).unwrap();
    let unaffected = other.pipeline_for(AlphaMode::Opaque, false).unwrap();
    assert_ne!(pipeline, unaffected);
    for cutoff in [0.25, 0.75] {
        let instance = UnlitMaterial {
            alpha_mode: AlphaMode::Cutoff(cutoff),
            ..Default::default()
        };
        let selected = res.program(&library, &groups, "unlit_a", material).unwrap();
        assert!(Arc::ptr_eq(&first, &selected));
        assert_eq!(
            selected
                .pipeline_for(instance.alpha_mode, instance.double_sided)
                .unwrap(),
            pipeline
        );
    }
    for state in [AlphaMode::Opaque, AlphaMode::Cutoff(0.5), AlphaMode::Blend] {
        for sided in [false, true] {
            assert_ne!(
                first.pipeline_for(state, sided).unwrap(),
                other.pipeline_for(state, sided).unwrap()
            );
        }
    }
    first.gpu_driven_pipeline().unwrap();
    assert!(!first.supports_bindless());
    let builtin = res
        .program(&library, &groups, "unlit_forward", res.material_bg_layout)
        .unwrap();
    assert_eq!(
        res.builtin().pipeline_for(AlphaMode::Opaque, false).unwrap(),
        builtin.pipeline_for(AlphaMode::Opaque, false).unwrap()
    );
    let different_layout = other_material_layout(&gpu, &mut groups);
    assert_ne!(
        res.program(&library, &groups, "unlit_a", different_layout)
            .unwrap()
            .pipeline_for(AlphaMode::Opaque, false)
            .unwrap(),
        pipeline
    );
    let mut variants = ShaderVariantCache::new(library.clone());
    let mut modules = ShaderModuleStore::new();
    variants
        .get_or_create(&VariantKey::new("unlit_a", Default::default()), &gpu, &mut modules)
        .unwrap();
    let updated = packages::library(40);
    variants.replace_library(updated.clone(), Some(&mut modules), Some(&mut gpu.pipeline_cache()));
    assert_ne!(
        first.pipeline_for(AlphaMode::Opaque, false).unwrap(),
        pipeline,
        "invalidation retires the old unlit pipeline"
    );
    assert_eq!(other.pipeline_for(AlphaMode::Opaque, false).unwrap(), unaffected);
    let replacement = res.program(&updated, &groups, "unlit_a", material).unwrap();
    assert!(!Arc::ptr_eq(&first, &replacement));
    assert_ne!(replacement.pipeline_for(AlphaMode::Opaque, false).unwrap(), pipeline);
    assert!(Arc::ptr_eq(
        &other,
        &res.program(&updated, &groups, "unlit_b", material).unwrap()
    ));
    assert_eq!(other.pipeline_for(AlphaMode::Opaque, false).unwrap(), unaffected);
    let settings = acacia_render::RenderTargetSettings {
        hdr_format: acacia_rhi::TextureFormat::Rgba8Unorm,
        ..Default::default()
    };
    let res = res.retargeted(&gpu, &updated, &groups, &settings).unwrap();
    assert_ne!(
        res.program(&updated, &groups, "unlit_b", material)
            .unwrap()
            .pipeline_for(AlphaMode::Opaque, false)
            .unwrap(),
        unaffected
    );
}
