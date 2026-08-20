
use super::*;
use acacia_shader::ShaderVariantSet;

/// Exercises one of each resource class plus a written storage buffer.
const RESOURCE_WGSL: &str = r#"struct Params { scale: f32 };
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(1) @binding(0) var<storage, read_write> out_data: array<vec4<f32>>;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    return vec4<f32>(pos[idx] * params.scale, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let color = textureSample(tex, samp, pos.xy);
    out_data[0] = color;
    return color;
}
"#;

const RESOURCE_SET: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "resource_set",
    root_path: "resource.wgsl",
    root_source: RESOURCE_WGSL,
    includes: &[],
    define_sets: &[&[]],
}];

#[test]
fn emits_both_targets_with_real_bindings() {
    let report = emit_registries(&[("doctored-crate", RESOURCE_SET)], EmitTarget::ALL)
        .unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(report.corpus_variants, 1);
    assert_eq!(report.count_for(EmitTarget::Msl), 1);
    assert_eq!(report.count_for(EmitTarget::SpirV), 1);

    let msl = report
        .artifacts
        .iter()
        .find(|a| a.target == EmitTarget::Msl)
        .unwrap();
    let source = std::str::from_utf8(&msl.bytes).expect("MSL must be UTF-8");
    assert!(source.contains("#include <metal_stdlib>"), "{source}");
    // Deterministic per-class slots: first buffer, texture, sampler all
    // land on slot 0; the read_write storage buffer is mutable (device).
    assert!(source.contains("[[buffer(0)]]"), "{source}");
    assert!(source.contains("[[texture(0)]]"), "{source}");
    assert!(source.contains("[[sampler(0)]]"), "{source}");
    assert_eq!(msl.entry_points.len(), 2);
    for ep in &msl.entry_points {
        assert!(
            source.contains(&ep.emitted_name),
            "MSL must contain entry point '{}'",
            ep.emitted_name
        );
    }

    let spirv = report
        .artifacts
        .iter()
        .find(|a| a.target == EmitTarget::SpirV)
        .unwrap();
    assert_eq!(spirv.bytes.len() % 4, 0);
    let magic = u32::from_le_bytes(spirv.bytes[0..4].try_into().unwrap());
    assert_eq!(magic, 0x0723_0203, "SPIR-V magic number");
    let version = u32::from_le_bytes(spirv.bytes[4..8].try_into().unwrap());
    assert_eq!(version, 0x0001_0300, "SPIR-V 1.3");
    assert_eq!(spirv.entry_points.len(), 2);
    assert_eq!(
        spirv.entry_points[0].name,
        spirv.entry_points[0].emitted_name
    );

    assert_eq!(msl.content_key, spirv.content_key);
    assert_eq!(
        msl.file_name(),
        format!("resource_set.{:016x}.msl", msl.content_key)
    );
}

#[test]
fn reflection_captures_resource_shapes_and_visibility() {
    let report = emit_registries(&[("doctored-crate", RESOURCE_SET)], EmitTarget::ALL)
        .unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(report.reflections.len(), 1);
    let reflection = &report.reflections[0];
    assert_eq!(reflection.crate_name, "doctored-crate");
    assert_eq!(reflection.set_name, "resource_set");
    assert_eq!(reflection.content_key, report.artifacts[0].content_key);
    assert_eq!(
        reflection.file_name(),
        format!("resource_set.{:016x}.reflect.json", reflection.content_key)
    );

    assert_eq!(reflection.groups.len(), 2);
    let group0 = &reflection.groups[0];
    assert_eq!(group0.group, 0);
    assert_eq!(group0.entries.len(), 3);

    let params = &group0.entries[0];
    assert_eq!(params.binding, 0);
    assert_eq!(params.visibility, vec![EntryPointStage::Vertex]);
    assert_eq!(params.count, None);
    assert_eq!(
        params.ty,
        BindingType::UniformBuffer {
            min_binding_size: Some(4),
        },
        "struct Params {{ scale: f32 }} is 4 bytes"
    );

    let tex = &group0.entries[1];
    assert_eq!(tex.binding, 1);
    assert_eq!(tex.visibility, vec![EntryPointStage::Fragment]);
    assert_eq!(
        tex.ty,
        BindingType::SampledTexture {
            sample_type: TextureSampleType::Float,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        }
    );

    let samp = &group0.entries[2];
    assert_eq!(samp.binding, 2);
    assert_eq!(samp.visibility, vec![EntryPointStage::Fragment]);
    assert_eq!(samp.ty, BindingType::Sampler { comparison: false });

    let group1 = &reflection.groups[1];
    assert_eq!(group1.group, 1);
    assert_eq!(group1.entries.len(), 1);
    let out_data = &group1.entries[0];
    assert_eq!(out_data.binding, 0);
    assert_eq!(out_data.visibility, vec![EntryPointStage::Fragment]);
    assert_eq!(
        out_data.ty,
        BindingType::StorageBuffer {
            read_only: false,
            min_binding_size: Some(16),
        },
        "runtime-sized array is sized as one vec4<f32> element"
    );

    assert_eq!(reflection.entry_points.len(), 2);
    assert_eq!(reflection.entry_points[0].name, "vs_main");
    assert_eq!(reflection.entry_points[0].stage, EntryPointStage::Vertex);
    assert_eq!(reflection.entry_points[0].workgroup_size, None);
    assert_eq!(reflection.entry_points[1].name, "fs_main");
    assert_eq!(reflection.entry_points[1].stage, EntryPointStage::Fragment);
    assert_eq!(reflection.entry_points[1].workgroup_size, None);
}

#[test]
fn broken_set_aggregates_pre_codegen_failure() {
    const BROKEN: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "broken",
        root_path: "broken.wgsl",
        root_source: "fn bad( -> f32 {\n",
        includes: &[],
        define_sets: &[&[]],
    }];

    let err = emit_registries(&[("doctored-crate", BROKEN)], EmitTarget::ALL)
        .expect_err("broken WGSL must fail emission");
    assert_eq!(err.failures.len(), 1);
    let failure = &err.failures[0];
    assert_eq!(failure.crate_name, "doctored-crate");
    assert_eq!(failure.set_name, "broken");
    assert_eq!(failure.target, None, "failure precedes codegen");
    assert!(err.to_string().contains("(wgsl)"), "{err}");
}
