use super::*;
use acacia_core::ShaderBackend;
use acacia_shader::ShaderVariantSet;

const SOURCE: &str = r#"@compute @workgroup_size(1)
fn main() {}
"#;
const SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "package_fixture",
    root_path: "package_fixture.wgsl",
    root_source: SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

#[test]
fn define_sets_keep_distinct_entry_namespaces_even_when_the_wgsl_is_identical() {
    const NAMESPACE_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "namespace_fixture",
        root_path: "namespace_fixture.wgsl",
        root_source: SOURCE,
        includes: &[],
        define_sets: &[&["FLAG_A"], &["FLAG_B"]],
    }];
    let variants = prepare_variants(&[("fixture", NAMESPACE_SETS)]).unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0].wgsl, variants[1].wgsl);
    assert_eq!(variants[0].interface_digest, variants[1].interface_digest);
    let first = variants[0].entries[0].id;
    let second = variants[1].entries[0].id;
    assert_eq!(first.local(), second.local());
    assert_ne!(first.namespace(), second.namespace());
}

#[test]
fn wgpu_packages_preserve_unsigned_overrides_and_immediate_data_size() {
    const IMMEDIATE_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "immediate_fixture",
        root_path: "immediate_fixture.wgsl",
        root_source: r#"
@id(7) override AMOUNT: u32 = 2u;
var<immediate> value: u32;
@group(0) @binding(0) var<storage, read_write> output: array<u32>;
@compute @workgroup_size(1) fn main() { output[0] = AMOUNT + value; }
"#,
        includes: &[],
        define_sets: &[&[]],
    }];
    let library = build_shader_library(&[("fixture", IMMEDIATE_SETS)], &[ShaderBackend::Wgpu]).unwrap();
    let package = library.iter().next().unwrap().1;
    assert_eq!(package.overrides().len(), 1);
    assert_eq!(package.overrides()[0].name, "AMOUNT");
    assert_eq!(package.overrides()[0].id, 7);
    assert_eq!(package.overrides()[0].ty, acacia_rhi::PipelineConstantType::U32);
    let artifact = package.artifact(BackendId::WGPU).unwrap();
    let abi = acacia_rhi_wgpu::decode_wgpu_backend_abi(&artifact.artifact.backend_abi).unwrap();
    assert_eq!(abi.immediate_data_size, 4);
    assert_eq!(abi.immediate_stages, acacia_rhi::ShaderStages::COMPUTE);
}

#[cfg(target_os = "macos")]
const METAL_BINDING_SOURCE: &str = r#"@group(0) @binding(0)
var<storage, read_write> values: array<u32>;

@compute @workgroup_size(1)
fn main() {
    values[0] = values[0] + 1u;
}
"#;
#[cfg(target_os = "macos")]
const METAL_BINDING_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "metal_binding_fixture",
    root_path: "metal_binding_fixture.wgsl",
    root_source: METAL_BINDING_SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

#[test]
fn empty_metal_library_is_baked_and_round_trips() {
    let registries: [acacia_shader_groups::CrateRegistry; 0] = [];
    assert!(registries.is_empty());

    for backends in [
        &[ShaderBackend::Metal][..],
        &[ShaderBackend::Metal, ShaderBackend::Wgpu][..],
    ] {
        let library = build_shader_library(&registries, backends).unwrap();
        assert!(library.is_empty());

        let encoded = library.encode().unwrap();
        assert_eq!(encoded.as_slice(), acacia_shader::EMPTY_SHADER_LIBRARY.as_slice());
        let decoded = ShaderLibrary::decode(&encoded).unwrap();
        assert!(decoded.is_empty());
    }
}

#[test]
fn wgpu_library_is_baked_and_round_trips() {
    let library = build_shader_library(&[("fixture", SETS)], &[ShaderBackend::Wgpu]).unwrap();
    assert_eq!(library.len(), 1);
    let encoded = library.encode().unwrap();
    let decoded = ShaderLibrary::decode(&encoded).unwrap();
    let package = decoded.iter().next().unwrap().1;
    assert!(package.artifact(BackendId::WGPU).is_some());
    assert!(package.artifact(BackendId::METAL).is_none());
    assert_eq!(package.entries()[0].stage, acacia_rhi::ShaderStage::Compute);
}

#[test]
fn backend_selection_must_be_nonempty_and_unique() {
    assert!(build_shader_library(&[("fixture", SETS)], &[]).is_err());
    assert!(build_shader_library(&[("fixture", SETS)], &[ShaderBackend::Wgpu, ShaderBackend::Wgpu]).is_err());
}

#[test]
fn artifact_digest_changes_with_backend_payload() {
    let first = artifact(
        BackendId::WGPU,
        ArtifactFormatId::WGPU_WGSL,
        Arc::from([1]),
        Arc::from([2]),
    );
    let second = artifact(
        BackendId::WGPU,
        ArtifactFormatId::WGPU_WGSL,
        Arc::from([3]),
        Arc::from([2]),
    );
    assert_ne!(first.digest, second.digest);
}

#[test]
fn project_root_is_baked_and_include_stays_build_only() {
    let sources = [
        ProjectShaderSource {
            library_key: "project://root".to_string(),
            virtual_path: "assets/shaders/root.wgsl".to_string(),
            source: r#"#import "common.wgsl"
struct Parameters {
    multiplier: vec4<f32>,
}

@group(0) @binding(0)
var<storage, read_write> values: array<f32>;
@group(0) @binding(1)
var<uniform> parameters: Parameters;

@compute @workgroup_size(8, 2, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    values[id.x] = scale_value(values[id.x], parameters.multiplier.x);
}
"#
            .to_string(),
        },
        ProjectShaderSource {
            library_key: "project://common".to_string(),
            virtual_path: "assets/shaders/common.wgsl".to_string(),
            source: "fn scale_value(value: f32, multiplier: f32) -> f32 { return value * multiplier; }\n".to_string(),
        },
    ];

    let (library, built) =
        build_player_shader_library(&[], &sources, &[], &[ShaderBackend::Wgpu], None, &|| false).unwrap();
    let root = built
        .iter()
        .find(|shader| shader.library_key == "project://root")
        .unwrap();
    let include = built
        .iter()
        .find(|shader| shader.library_key == "project://common")
        .unwrap();
    assert!(include.asset.is_none());

    let asset = root.asset.as_ref().expect("entry-point root must be baked");
    assert!(library.package(asset.key()).is_ok());
    let metadata = asset.compute().expect("compute metadata must be reflected");
    assert_eq!(metadata.kernels()[0].name, "main");
    assert_eq!(metadata.kernels()[0].workgroup_size, [8, 2, 1]);
    assert_eq!(metadata.kernels()[0].bindings, vec![0, 1]);
    assert_eq!(metadata.storage_buffers()[0].name, "values");
    assert_eq!(metadata.uniform_buffers()[0].name, "parameters");
    assert_eq!(metadata.uniforms()[0].name, "multiplier");
    assert_eq!(metadata.uniform_size(), 16);

    let encoded = asset.encode().unwrap();
    assert_eq!(&encoded[..4], b"ACSA");
    assert!(!encoded.windows(b"@compute".len()).any(|window| window == b"@compute"));
    assert_eq!(Shader::decode(&encoded).unwrap(), *asset);
}

#[test]
fn public_surface_abi_is_composed_into_aot_artifact() {
    let project = [ProjectShaderSource {
        library_key: "project://surface".to_string(),
        virtual_path: "assets/shaders/surface.wgsl".to_string(),
        source: format!(
            r#"#import "{}"

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    return input.color;
}}
"#,
            crate::SURFACE_SHADER_IMPORT
        ),
    }];
    let (library, built) =
        build_player_shader_library(&[], &project, &[], &[ShaderBackend::Wgpu], None, &|| false).unwrap();
    let asset = built[0]
        .asset
        .as_ref()
        .expect("entry-point shader must have a runtime asset");
    let descriptor = library.package(asset.key()).unwrap().artifact(BackendId::WGPU).unwrap();
    let wgsl = std::str::from_utf8(&descriptor.artifact.payload).unwrap();

    assert!(!wgsl.contains("#import"));
    assert!(wgsl.contains("struct AcaciaSurfaceVertexInput"));
    assert!(wgsl.contains("fn acacia_surface_vertex_at"));
    assert_ne!(descriptor.package_digest, [0; 32]);
}

#[test]
fn project_shader_paths_and_library_keys_must_be_unique() {
    let duplicate_key = [
        ProjectShaderSource {
            library_key: "project://same".to_string(),
            virtual_path: "a.wgsl".to_string(),
            source: SOURCE.to_string(),
        },
        ProjectShaderSource {
            library_key: "project://same".to_string(),
            virtual_path: "b.wgsl".to_string(),
            source: SOURCE.to_string(),
        },
    ];
    assert!(
        build_player_shader_library(&[], &duplicate_key, &[], &[ShaderBackend::Wgpu], None, &|| false)
            .err()
            .expect("duplicate library key must fail")
            .to_string()
            .contains("library key")
    );

    let duplicate_path = [
        ProjectShaderSource {
            library_key: "project://a".to_string(),
            virtual_path: "same.wgsl".to_string(),
            source: SOURCE.to_string(),
        },
        ProjectShaderSource {
            library_key: "project://b".to_string(),
            virtual_path: "same.wgsl".to_string(),
            source: SOURCE.to_string(),
        },
    ];
    assert!(
        build_player_shader_library(&[], &duplicate_path, &[], &[ShaderBackend::Wgpu], None, &|| false)
            .err()
            .expect("duplicate virtual path must fail")
            .to_string()
            .contains("shader path")
    );
}

#[test]
fn project_compute_rejects_sampler_runtime_surface() {
    let project = [ProjectShaderSource {
        library_key: "project://sampler".to_string(),
        virtual_path: "assets/shaders/sampler.wgsl".to_string(),
        source: r#"@group(0) @binding(0) var source_sampler: sampler;
@group(0) @binding(1) var source_texture: texture_2d<f32>;

@compute @workgroup_size(1)
fn main() {
    _ = textureSampleLevel(source_texture, source_sampler, vec2<f32>(0.5), 0.0);
}
"#
        .to_string(),
    }];
    let error = build_player_shader_library(&[], &project, &[], &[ShaderBackend::Wgpu], None, &|| false)
        .err()
        .expect("sampler-backed ComputeShader must fail");

    assert!(error.to_string().contains("unsupported binding 0"));
}

#[test]
#[cfg(target_os = "macos")]
fn project_root_joins_the_shared_engine_metal_library() {
    let project = [ProjectShaderSource {
        library_key: "project://metal-compute".to_string(),
        virtual_path: "assets/shaders/metal-compute.wgsl".to_string(),
        source: SOURCE.to_string(),
    }];
    let (library, built) =
        build_player_shader_library(&[], &project, &[], &[ShaderBackend::Metal], None, &|| false).unwrap();
    let asset = built[0].asset.as_ref().unwrap();
    let project_package = library.package(asset.key()).unwrap();
    assert!(project_package.artifact(BackendId::WGPU).is_none());

    let first_payload = &library
        .iter()
        .next()
        .unwrap()
        .1
        .artifact(BackendId::METAL)
        .unwrap()
        .artifact
        .payload;
    assert!(library.iter().all(|(_, package)| Arc::ptr_eq(
        first_payload,
        &package.artifact(BackendId::METAL).unwrap().artifact.payload
    )));

    let decoded = ShaderLibrary::decode(&library.encode().unwrap()).unwrap();
    let decoded_first = &decoded
        .iter()
        .next()
        .unwrap()
        .1
        .artifact(BackendId::METAL)
        .unwrap()
        .artifact
        .payload;
    assert!(decoded.iter().all(|(_, package)| Arc::ptr_eq(
        decoded_first,
        &package.artifact(BackendId::METAL).unwrap().artifact.payload
    )));
}

#[test]
#[cfg(target_os = "macos")]
fn metal_library_contains_only_metal_artifact() {
    let library = build_shader_library(&[("fixture", METAL_BINDING_SETS)], &[ShaderBackend::Metal]).unwrap();
    let encoded = library.encode().unwrap();
    let decoded = ShaderLibrary::decode(&encoded).unwrap();
    let package = decoded.iter().next().unwrap().1;
    let metal = package.artifact(BackendId::METAL).unwrap();
    assert!(!metal.artifact.payload.is_empty());
    assert!(package.artifact(BackendId::WGPU).is_none());
    let abi = acacia_rhi_metal::decode_metal_backend_abi(&metal.artifact.backend_abi).unwrap();
    assert_eq!(abi.shader.entry_points.len(), 1);
    assert_eq!(abi.shader.entry_points[0].extension.bindings.len(), 1);
}
