use std::sync::Arc;

use acacia_gpu::ShaderArtifactPackage;
use acacia_gpu::{BindGroupStore, GpuDevice, PipelineCache, ShaderEntryPoint, ShaderModuleStore};
use acacia_gpu_test_support::GpuTestHarness;
use acacia_render::RenderTargetSettings;
use acacia_rhi::BindGroupLayoutDescriptor;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId,
    ShaderStage, ShaderStages,
};
use acacia_rhi_wgpu::{WgpuBackendAbi, encode_wgpu_backend_abi};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};

use super::*;
use crate::engine::MaterialEngine as _;
use crate::material::MaterialPassMask;
use crate::shader_graph::{PendingShaderGraphMaterial, ShaderGraphMaterial};

const UNLIT_WGSL: &str = r#"
@vertex
fn vs_main(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return vec4<f32>(position, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
"#;

fn wgpu_test_device() -> Option<GpuDevice> {
    static GPU: GpuTestHarness = GpuTestHarness::new();
    GPU.get_or_probe(|| {
        let device = GpuDevice::new_with_backend_factory(
            None,
            &acacia_gpu_test_support::gpu_test_graphics_config(),
            "wgpu",
            Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
        )?;
        acacia_gpu_test_support::validate_gpu_test_adapter(device)
    })
}

#[test]
fn pipeline_state_covers_supported_render_paths() {
    let hdr = TextureFormat::Rgba16Float;
    let opaque = graph_pipeline_state(ShaderGraphMaster::Unlit, AlphaMode::Opaque, false, hdr).unwrap();
    assert_eq!(opaque.label, "shader_graph_forward_opaque");
    assert_eq!(opaque.cull_mode, Some(Face::Back));
    assert!(opaque.depth_write_enabled);
    assert_eq!(opaque.color_targets.len(), 1);
    assert_eq!(opaque.color_targets[0].as_ref().unwrap().blend, None);

    let cutoff = graph_pipeline_state(ShaderGraphMaster::Unlit, AlphaMode::Cutoff(0.375), true, hdr).unwrap();
    assert_eq!(cutoff.cull_mode, None);
    assert!(cutoff.depth_write_enabled);

    let blended = graph_pipeline_state(ShaderGraphMaster::Unlit, AlphaMode::Blend, false, hdr).unwrap();
    assert_eq!(blended.label, "shader_graph_forward_blend");
    assert!(!blended.depth_write_enabled);
    assert_eq!(
        blended.color_targets[0].as_ref().unwrap().blend,
        Some(BlendState::ALPHA_BLENDING)
    );

    let pbr = graph_pipeline_state(ShaderGraphMaster::Pbr, AlphaMode::Opaque, false, hdr).unwrap();
    assert_eq!(pbr.label, "shader_graph_gbuffer");
    assert_eq!(pbr.color_targets, gbuffer_color_targets());
    assert!(pbr.depth_write_enabled);
    assert!(matches!(
        graph_pipeline_state(ShaderGraphMaster::Pbr, AlphaMode::Blend, false, hdr),
        Err(ShaderGraphPipelineError::BlendedPbr)
    ));
}

#[test]
fn graph_pipeline_reuses_gpu_cache_across_cutoffs() {
    let Some(gpu) = wgpu_test_device() else {
        return;
    };
    let graph_asset = acacia_core::AssetId::new();
    let opaque = material(graph_asset, AlphaMode::Opaque, false);
    let cutoff = material(graph_asset, AlphaMode::Cutoff(0.5), false);
    let higher_cutoff = material(graph_asset, AlphaMode::Cutoff(0.75), false);
    let key = opaque.shader_key();
    let library = Arc::new(ShaderLibrary::from_packages([(key, package())]).unwrap());
    let mut variants = ShaderVariantCache::new(library);
    let mut modules = ShaderModuleStore::new();
    let mut pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let layouts = pipeline_layouts(&gpu, &mut bind_groups);
    let material_layout = empty_layout(&gpu, &mut bind_groups, "graph material");
    let target = RenderTargetSettings::default();

    let first = prepare_graph_pipeline(
        &gpu,
        &mut variants,
        &mut modules,
        &mut pipelines,
        &bind_groups,
        &opaque,
        material_layout,
        layouts,
        target,
    )
    .unwrap();
    let reused = prepare_graph_pipeline(
        &gpu,
        &mut variants,
        &mut modules,
        &mut pipelines,
        &bind_groups,
        &opaque,
        material_layout,
        layouts,
        target,
    )
    .unwrap();
    let cutoff_pipeline = prepare_graph_pipeline(
        &gpu,
        &mut variants,
        &mut modules,
        &mut pipelines,
        &bind_groups,
        &cutoff,
        material_layout,
        layouts,
        target,
    )
    .unwrap();

    assert_eq!(first, reused);
    assert_eq!(first, cutoff_pipeline);
    let higher_cutoff_pipeline = prepare_graph_pipeline(
        &gpu,
        &mut variants,
        &mut modules,
        &mut pipelines,
        &bind_groups,
        &higher_cutoff,
        material_layout,
        layouts,
        target,
    )
    .unwrap();
    assert_eq!(cutoff_pipeline, higher_cutoff_pipeline);
    assert!(pipelines.get_render(first).is_ok());
    assert!(opaque.pass_info().passes.contains(MaterialPassMask::FORWARD));
}

fn material(graph_asset: acacia_core::AssetId, alpha_mode: AlphaMode, double_sided: bool) -> ShaderGraphMaterial {
    ShaderGraphMaterial::pending(
        graph_asset,
        alpha_mode,
        double_sided,
        PendingShaderGraphMaterial {
            properties: Default::default(),
            textures: Default::default(),
        },
    )
    .resolve(
        Arc::new(acacia_shader::ShaderGraphReflection {
            master: ShaderGraphMaster::Unlit,
            uniform_size: 16,
            alpha_cutoff_offset: 0,
            uniform_defaults: vec![0; 16],
            uniforms: Vec::new(),
            textures: Vec::new(),
        }),
        Default::default(),
    )
    .unwrap()
}

fn pipeline_layouts(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GraphPipelineLayouts {
    GraphPipelineLayouts {
        camera: empty_layout(gpu, bind_groups, "camera"),
        empty: empty_layout(gpu, bind_groups, "empty"),
        model: empty_layout(gpu, bind_groups, "model"),
    }
}

fn empty_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore, label: &str) -> GpuBindGroupLayoutId {
    bind_groups.create_layout(
        gpu,
        &BindGroupLayoutDescriptor {
            label: Some(label.to_owned()),
            entries: Vec::new(),
        },
    )
}

fn package() -> ShaderArtifactPackage {
    let vertex = ShaderEntryPointId::new(91, 1).unwrap();
    let fragment = ShaderEntryPointId::new(91, 2).unwrap();
    let interface_digest = [0x31; 32];
    let abi = WgpuBackendAbi {
        shader: ShaderAbi {
            interface_digest,
            entry_points: vec![
                ShaderAbiEntry {
                    id: vertex,
                    stage: ShaderStage::Vertex,
                    emitted_symbol: "vs_main".to_owned(),
                    extension: (),
                },
                ShaderAbiEntry {
                    id: fragment,
                    stage: ShaderStage::Fragment,
                    emitted_symbol: "fs_main".to_owned(),
                    extension: (),
                },
            ],
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: Some("shader graph pipeline test".to_owned()),
            package_digest: [0x11; 32],
            artifact_digest: [0x21; 32],
            interface_digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: UNLIT_WGSL.as_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        }],
        vec![
            ShaderEntryPoint {
                stage: ShaderStage::Vertex,
                name: "vs_main".to_owned(),
                id: vertex,
            },
            ShaderEntryPoint {
                stage: ShaderStage::Fragment,
                name: "fs_main".to_owned(),
                id: fragment,
            },
        ],
        Vec::new(),
    )
    .unwrap()
}
