//! Variant-compile coverage for the `LOD_CROSSFADE` shader feature.
//!
//! Commit 2.4 (this commit) makes PBR / Lit / Stylized compile two render
//! pipelines per (alpha-mode, ...) slot: one baseline variant and one with
//! `LOD_CROSSFADE` defined. Per-draw selection wires up in commit 2.6 (the
//! crossfade variants are intentionally unused today). The shader body that
//! actually consumes the flag lands in commit 2.5; an `#ifdef` over an empty
//! body is still a meaningful variant — the preprocessor cache key differs
//! even if the produced WGSL is byte-identical.
//!
//! This test exercises two things:
//!
//! 1. The two `VariantKey` shapes (with and without `LOD_CROSSFADE`) are
//!    distinct and the `LOD_CROSSFADE` key actually contains that string.
//! 2. When a GPU adapter is available, both shader-module variants compile
//!    successfully for PBR / Lit / Stylized and the corresponding
//!    `*PipelineRes` types produce distinct baseline and crossfade pipelines.
//!
//! The Lit pipeline construction is conditional on adapter `max_bind_groups`
//! support because the existing forward-plus path consumes six bind groups
//! (groups 0..5), exceeding the engine's default request of five. That is
//! tracked as a separate fix and is unrelated to the LOD crossfade feature.

use std::collections::BTreeSet;

use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice};
use acacia_material::{
    create_model_bind_group_layout, AlphaMode, CameraUniformBuffer, InstanceGpuBuffer, LightBuffer,
    LitMaterial, LitPipelineRes, PbrMaterial, PbrPipelineRes, StylizedMaterial,
    StylizedPipelineRes,
};
use acacia_render::RenderTargetSettings;
use acacia_shader::VariantKey;

fn try_init_gpu() -> Option<&'static GpuDevice> {
    use std::mem::ManuallyDrop;
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<ManuallyDrop<GpuDevice>>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => Some(ManuallyDrop::new(device)),
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    })
    .as_ref()
    .map(|d| &**d)
}

fn baseline_key(path: &str) -> VariantKey {
    VariantKey::new(path, BTreeSet::new())
}

fn crossfade_key(path: &str) -> VariantKey {
    let mut defines = BTreeSet::new();
    defines.insert("LOD_CROSSFADE".to_string());
    VariantKey::new(path, defines)
}

#[test]
fn variant_keys_for_each_pipeline_differ_with_lod_crossfade() {
    for path in [
        "shaders/pbr/gbuffer.wgsl",
        "shaders/lit/forward.wgsl",
        "shaders/stylized/forward.wgsl",
    ] {
        let base = baseline_key(path);
        let cross = crossfade_key(path);

        assert_ne!(
            base, cross,
            "{path}: baseline and crossfade variant keys must not collide",
        );
        assert!(
            !base.defines.contains("LOD_CROSSFADE"),
            "{path}: baseline variant key must not contain LOD_CROSSFADE",
        );
        assert!(
            cross.defines.contains("LOD_CROSSFADE"),
            "{path}: crossfade variant key must contain LOD_CROSSFADE",
        );
        assert_eq!(
            cross.defines.len(),
            1,
            "{path}: crossfade variant key should carry only the LOD_CROSSFADE flag",
        );
    }
}

/// Both the baseline and the `LOD_CROSSFADE` preprocessed sources for every
/// material must parse and naga-validate. This is the GPU-free half of the
/// "the variant compiles" claim.
#[test]
fn shader_sources_for_each_material_validate_with_and_without_lod_crossfade() {
    let mut crossfade = BTreeSet::new();
    crossfade.insert("LOD_CROSSFADE".to_string());

    for (path, base_src, cross_src) in [
        (
            "shaders/pbr/gbuffer.wgsl",
            PbrMaterial::gbuffer_shader_source(),
            PbrMaterial::gbuffer_shader_source_with_defines(&crossfade),
        ),
        (
            "shaders/lit/forward.wgsl",
            LitMaterial::shader_source(),
            LitMaterial::shader_source_with_defines(&crossfade),
        ),
        (
            "shaders/stylized/forward.wgsl",
            StylizedMaterial::shader_source(),
            StylizedMaterial::shader_source_with_defines(&crossfade),
        ),
    ] {
        let base_module = naga::front::wgsl::parse_str(&base_src)
            .unwrap_or_else(|e| panic!("{path}: baseline WGSL failed to parse: {e}"));
        let cross_module = naga::front::wgsl::parse_str(&cross_src)
            .unwrap_or_else(|e| panic!("{path}: LOD_CROSSFADE WGSL failed to parse: {e}"));

        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&base_module)
            .unwrap_or_else(|e| panic!("{path}: baseline WGSL failed naga validation: {e:?}"));
        validator
            .validate(&cross_module)
            .unwrap_or_else(|e| panic!("{path}: LOD_CROSSFADE WGSL failed naga validation: {e:?}"));
    }
}

#[test]
fn pbr_pipeline_compiles_both_variants() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer = InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let target_settings = RenderTargetSettings::default();

    let pbr = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    // Both variant accessors must hand back distinct pipeline references.
    let opaque_base = pbr.opaque_pipeline(false, false) as *const wgpu::RenderPipeline;
    let opaque_cross = pbr.opaque_pipeline(true, false) as *const wgpu::RenderPipeline;
    assert_ne!(
        opaque_base, opaque_cross,
        "opaque and opaque_crossfade should be distinct RenderPipeline objects",
    );
    let transparent_base = pbr.transparent_pipeline(false, false) as *const wgpu::RenderPipeline;
    let transparent_cross = pbr.transparent_pipeline(true, false) as *const wgpu::RenderPipeline;
    assert_ne!(
        transparent_base, transparent_cross,
        "transparent and transparent_crossfade should be distinct RenderPipeline objects",
    );
}

#[test]
fn lit_pipeline_compiles_both_variants() {
    let Some(gpu) = try_init_gpu() else { return };

    // The lit forward-plus shader binds storage buffers at @group(5), which
    // requires `max_bind_groups >= 6`. The engine's current default device
    // request caps at 5 (pre-existing limitation, tracked separately); skip
    // the full pipeline build there. The shader-source naga validation in
    // `shader_sources_for_each_material_validate_with_and_without_lod_crossfade`
    // still covers the variant-compile claim for the Lit shader text.
    if gpu.device().limits().max_bind_groups < 6 {
        eprintln!(
            "skipping LitPipelineRes construction: device max_bind_groups = {}, need >= 6",
            gpu.device().limits().max_bind_groups,
        );
        return;
    }

    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer = InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let target_settings = RenderTargetSettings::default();

    let lit = LitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    let base = lit.pipeline_for_mode_with_crossfade(AlphaMode::Opaque, false, false)
        as *const wgpu::RenderPipeline;
    let cross = lit.pipeline_for_mode_with_crossfade(AlphaMode::Opaque, false, true)
        as *const wgpu::RenderPipeline;
    assert_ne!(
        base, cross,
        "lit opaque baseline and crossfade variants should be distinct pipelines",
    );

    // Forward-plus variants must also differ.
    let fp_base = lit.pipeline_for_mode_with_crossfade(AlphaMode::Cutoff(0.5), true, false)
        as *const wgpu::RenderPipeline;
    let fp_cross = lit.pipeline_for_mode_with_crossfade(AlphaMode::Cutoff(0.5), true, true)
        as *const wgpu::RenderPipeline;
    assert_ne!(
        fp_base, fp_cross,
        "lit forward-plus cutoff baseline and crossfade variants should be distinct pipelines",
    );
}

#[test]
fn stylized_pipeline_compiles_both_variants() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer = InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let target_settings = RenderTargetSettings::default();

    let stylized = StylizedPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    let base = stylized.pipeline_for_with_crossfade(AlphaMode::Opaque, false)
        as *const wgpu::RenderPipeline;
    let cross = stylized.pipeline_for_with_crossfade(AlphaMode::Opaque, true)
        as *const wgpu::RenderPipeline;
    assert_ne!(
        base, cross,
        "stylized opaque baseline and crossfade variants should be distinct pipelines",
    );
}
