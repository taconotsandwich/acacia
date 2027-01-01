use super::*;
use crate::compose_project_shader;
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
            surface: None,
            library_key: "project://root".to_string(),
            virtual_path: "assets/shaders/root.wgsl".to_string(),
            source: r#"#import "common.wgsl"
struct Parameters {
    multiplier: vec4<f32>,
}

var<storage, read_write> values: array<f32>;
var<uniform> parameters: Parameters;

@compute @workgroup_size(8, 2, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    values[id.x] = scale_value(values[id.x], parameters.multiplier.x);
}
"#
            .to_string(),
        },
        ProjectShaderSource {
            surface: None,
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
    assert!(library.package(acacia_shader::engine::shader_key(asset)).is_ok());
    let metadata = acacia_shader::engine::shader_compute(asset).expect("compute metadata must be reflected");
    assert_eq!(metadata.kernels()[0].name, "main");
    assert_eq!(metadata.kernels()[0].workgroup_size, [8, 2, 1]);
    assert_eq!(metadata.kernels()[0].bindings, vec![0, 1]);
    assert_eq!(metadata.storage_buffers()[0].name, "values");
    assert_eq!(metadata.uniform_buffers()[0].name, "parameters");
    assert_eq!(metadata.uniforms()[0].name, "multiplier");
    assert_eq!(metadata.uniform_size(), 16);

    let encoded = acacia_shader::engine::encode_shader(asset).unwrap();
    assert_eq!(&encoded[..4], b"ACSA");
    assert!(!encoded.windows(b"@compute".len()).any(|window| window == b"@compute"));
    assert_eq!(acacia_shader::engine::decode_shader(&encoded).unwrap(), *asset);
}

#[test]
fn public_surface_abi_is_composed_into_aot_artifact() {
    let project = [ProjectShaderSource {
        surface: None,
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
    let descriptor = library
        .package(acacia_shader::engine::shader_key(asset))
        .unwrap()
        .artifact(BackendId::WGPU)
        .unwrap();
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
            surface: None,
            library_key: "project://same".to_string(),
            virtual_path: "a.wgsl".to_string(),
            source: SOURCE.to_string(),
        },
        ProjectShaderSource {
            surface: None,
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
            surface: None,
            library_key: "project://a".to_string(),
            virtual_path: "same.wgsl".to_string(),
            source: SOURCE.to_string(),
        },
        ProjectShaderSource {
            surface: None,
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
        surface: None,
        library_key: "project://sampler".to_string(),
        virtual_path: "assets/shaders/sampler.wgsl".to_string(),
        source: r#"var source_sampler: sampler;
var source_texture: texture_2d<f32>;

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

/// Builds a project compute shader whose one input is `declaration`, a
/// storage texture the kernel writes.
fn build_storage_texture_project(
    declaration: &str,
    store: &str,
) -> Result<(ShaderLibrary, Vec<BuiltProjectShader>), ShaderLibraryBuildError> {
    let project = [ProjectShaderSource {
        surface: None,
        library_key: "project://storage".to_string(),
        virtual_path: "assets/shaders/storage.wgsl".to_string(),
        source: format!(
            r#"var image: {declaration};

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
    {store}
}}
"#
        ),
    }];
    build_player_shader_library(&[], &project, &[], &[ShaderBackend::Wgpu], None, &|| false)
}

fn storage_texture_project_error(declaration: &str, store: &str) -> String {
    build_storage_texture_project(declaration, store)
        .err()
        .expect("the storage texture must be refused")
        .to_string()
}

const STORE_COLOR: &str = "textureStore(image, vec2<i32>(id.xy), vec4<f32>(1.0));";

#[test]
fn project_compute_reflects_write_only_storage_texture_formats() {
    let formats = [
        ("rgba8unorm", acacia_gpu::TextureFormat::Rgba8Unorm),
        ("rgba16float", acacia_gpu::TextureFormat::Rgba16Float),
        ("r32float", acacia_gpu::TextureFormat::R32Float),
        ("rgba32float", acacia_gpu::TextureFormat::Rgba32Float),
    ];
    for (wgsl_format, format) in formats {
        let declaration = format!("texture_storage_2d<{wgsl_format}, write>");
        let (_, built) = build_storage_texture_project(&declaration, STORE_COLOR).unwrap();
        let asset = built[0].asset.as_ref().unwrap();
        let metadata = acacia_shader::engine::shader_compute(asset).unwrap();
        assert_eq!(metadata.kernels()[0].bindings, vec![0]);
        assert_eq!(
            metadata.storage_textures(),
            [acacia_gpu::ComputeStorageTextureLayout {
                name: "image".to_string(),
                binding: 0,
                format,
            }],
            "{wgsl_format}"
        );
        assert!(metadata.textures().is_empty());

        let encoded = acacia_shader::engine::encode_shader(asset).unwrap();
        assert_eq!(acacia_shader::engine::decode_shader(&encoded).unwrap(), *asset);
    }
}

#[test]
fn project_compute_refuses_storage_textures_it_cannot_only_write() {
    let read_write = storage_texture_project_error("texture_storage_2d<r32float, read_write>", STORE_COLOR);
    let read = storage_texture_project_error(
        "texture_storage_2d<r32float, read>",
        "_ = textureLoad(image, vec2<i32>(id.xy));",
    );

    for error in [read_write, read] {
        assert!(
            error.contains(
                "project compute shader 'project://storage' storage texture 'image' at binding 0 is not write-only"
            ),
            "{error}"
        );
    }
}

#[test]
fn project_compute_refuses_storage_texture_formats_without_storage_use() {
    let formats = [
        ("rg11b10ufloat", "Rg11B10Ufloat"),
        ("rg8unorm", "Rg8Unorm"),
        ("r8unorm", "R8Unorm"),
        ("rg16float", "Rg16Float"),
    ];
    for (wgsl_format, format) in formats {
        let error = storage_texture_project_error(&format!("texture_storage_2d<{wgsl_format}, write>"), STORE_COLOR);
        assert!(
            error.contains(&format!(
                "compute storage texture 'image' has format {format}, which not every backend"
            )),
            "{error}"
        );
    }
}

#[test]
fn project_compute_refuses_storage_texture_formats_without_a_texture_format() {
    let error = storage_texture_project_error(
        "texture_storage_2d<r32uint, write>",
        "textureStore(image, vec2<i32>(id.xy), vec4<u32>(1u));",
    );
    assert!(
        error.contains("storage texture 'image' at binding 0 has format R32Uint"),
        "{error}"
    );
}

#[test]
fn project_compute_refuses_storage_texture_arrays() {
    let error = storage_texture_project_error(
        "texture_storage_2d_array<r32float, write>",
        "textureStore(image, vec2<i32>(id.xy), 0, vec4<f32>(1.0));",
    );
    assert!(error.contains("unsupported binding 0"), "{error}");
}

#[test]
#[cfg(target_os = "macos")]
fn project_root_joins_the_shared_engine_metal_library() {
    let project = [ProjectShaderSource {
        surface: None,
        library_key: "project://metal-compute".to_string(),
        virtual_path: "assets/shaders/metal-compute.wgsl".to_string(),
        source: SOURCE.to_string(),
    }];
    let (library, built) =
        build_player_shader_library(&[], &project, &[], &[ShaderBackend::Metal], None, &|| false).unwrap();
    let asset = built[0].asset.as_ref().unwrap();
    let project_package = library.package(acacia_shader::engine::shader_key(&asset)).unwrap();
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

#[test]
fn compile_prepared_variant_builds_wgpu_and_ash_packages() {
    let source = ProjectShaderSource {
        surface: None,
        library_key: "project://single".to_string(),
        virtual_path: "assets/shaders/single.wgsl".to_string(),
        source: SOURCE.to_string(),
    };
    let composed = compose_project_shader(&source, &BTreeMap::new()).unwrap();
    let prepared = prepare_variant(composed).unwrap();

    let wgpu_pkg = compile_prepared_variant(&prepared, &[ShaderBackend::Wgpu], None, &|| false).unwrap();
    assert!(wgpu_pkg.artifact(BackendId::WGPU).is_some());
    assert!(wgpu_pkg.artifact(BackendId::VULKAN).is_none());

    let ash_pkg = compile_prepared_variant(&prepared, &[ShaderBackend::Ash], None, &|| false).unwrap();
    let ash = ash_pkg.artifact(BackendId::VULKAN).unwrap();
    assert!(ash.artifact.payload.starts_with(&0x0723_0203_u32.to_le_bytes()));
    let ash_abi = acacia_rhi_ash::decode_ash_backend_abi(&ash.artifact.backend_abi).unwrap();
    assert_eq!(ash_abi.shader.entry_points.len(), 1);

    let combined =
        compile_prepared_variant(&prepared, &[ShaderBackend::Ash, ShaderBackend::Wgpu], None, &|| false).unwrap();
    assert_eq!(combined.artifacts().len(), 2);
    assert!(combined.artifact(BackendId::WGPU).is_some());
    assert!(combined.artifact(BackendId::VULKAN).is_some());

    assert!(compile_prepared_variant(&prepared, &[], None, &|| false).is_err());
    assert!(compile_prepared_variant(&prepared, &[ShaderBackend::Wgpu, ShaderBackend::Wgpu], None, &|| false).is_err());
    let canceled = compile_prepared_variant(&prepared, &[ShaderBackend::Wgpu], None, &|| true).unwrap_err();
    assert!(matches!(
        canceled,
        ShaderLibraryBuildError::Process(err) if err.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled
    ));
}

#[test]
#[cfg(target_os = "macos")]
fn compile_prepared_variant_builds_metal_package() {
    let source = ProjectShaderSource {
        surface: None,
        library_key: "project://single-metal".to_string(),
        virtual_path: "assets/shaders/single-metal.wgsl".to_string(),
        source: METAL_BINDING_SOURCE.to_string(),
    };
    let composed = compose_project_shader(&source, &BTreeMap::new()).unwrap();
    let prepared = prepare_variant(composed).unwrap();

    let metal_pkg = compile_prepared_variant(&prepared, &[ShaderBackend::Metal], None, &|| false).unwrap();
    let metal = metal_pkg.artifact(BackendId::METAL).unwrap();
    assert!(!metal.artifact.payload.is_empty());
    assert!(metal_pkg.artifact(BackendId::WGPU).is_none());
    let abi = acacia_rhi_metal::decode_metal_backend_abi(&metal.artifact.backend_abi).unwrap();
    assert_eq!(abi.shader.entry_points.len(), 1);
    assert_eq!(abi.shader.entry_points[0].extension.bindings.len(), 1);
}

#[test]
fn shader_asset_for_variant_distinguishes_runnable_and_include_only() {
    let include_source = ProjectShaderSource {
        surface: None,
        library_key: "project://include".to_string(),
        virtual_path: "assets/shaders/include.wgsl".to_string(),
        source: "fn helper(x: f32) -> f32 { return x * 2.0; }\n".to_string(),
    };
    let include_prepared = prepare_variant(compose_project_shader(&include_source, &BTreeMap::new()).unwrap()).unwrap();
    assert!(shader_asset_for_variant(&include_prepared).unwrap().is_none());
    assert!(compile_prepared_variant(&include_prepared, &[ShaderBackend::Wgpu], None, &|| false).is_err());

    let compute_source = ProjectShaderSource {
        surface: None,
        library_key: "project://runnable".to_string(),
        virtual_path: "assets/shaders/runnable.wgsl".to_string(),
        source: SOURCE.to_string(),
    };
    let compute_prepared = prepare_variant(compose_project_shader(&compute_source, &BTreeMap::new()).unwrap()).unwrap();
    let asset = shader_asset_for_variant(&compute_prepared)
        .unwrap()
        .expect("runnable shader must produce a Shader asset");
    assert_eq!(acacia_shader::engine::shader_key(&asset).shader, "project://runnable");
    assert!(acacia_shader::engine::shader_compute(&asset).is_some());
}

#[test]
fn compiler_fingerprint_is_stable_and_tracks_abi_inputs() {
    let first = compiler_fingerprint();
    let second = compiler_fingerprint();
    assert_eq!(first, second);
    assert_ne!(first, [0; 32]);

    let abi = crate::project_shader_abi_digest();
    let mut altered_abi = abi;
    altered_abi[0] ^= 0xff;
    let base = compute_compiler_fingerprint("0.1.0", 0, 0, abi, &[("a", b"source")]);
    assert_ne!(
        base,
        compute_compiler_fingerprint("0.1.0", 0, 0, altered_abi, &[("a", b"source")])
    );
    assert_ne!(
        base,
        compute_compiler_fingerprint("0.1.0", 1, 0, abi, &[("a", b"source")])
    );
    assert_ne!(
        base,
        compute_compiler_fingerprint("0.1.0", 0, 1, abi, &[("a", b"source")])
    );
    assert_ne!(
        base,
        compute_compiler_fingerprint("0.2.0", 0, 0, abi, &[("a", b"source")])
    );
    assert_ne!(
        base,
        compute_compiler_fingerprint("0.1.0", 0, 0, abi, &[("a", b"modified")])
    );
}

#[test]
fn preprocess_project_shader_expands_imports_without_naga() {
    let mut imports = BTreeMap::new();
    imports.insert(
        "assets/shaders/helper.wgsl".to_string(),
        "fn broken_syntax( -> f32 { return 1.0; }\n".to_string(),
    );
    let source = ProjectShaderSource {
        surface: None,
        library_key: "project://broken".to_string(),
        virtual_path: "assets/shaders/root.wgsl".to_string(),
        source: "#import \"helper.wgsl\"\n".to_string(),
    };
    let preprocessed = crate::preprocess_project_shader(&source, &imports, &BTreeSet::new()).unwrap();
    assert!(preprocessed.wgsl.contains("broken_syntax"));
    assert!(compose_project_shader(&source, &imports).is_err());
}

#[test]
#[cfg(target_os = "macos")]
fn metal_toolchain_fingerprint_is_stable_and_nonzero_on_macos() {
    let first = metal_toolchain_fingerprint().unwrap();
    let second = metal_toolchain_fingerprint().unwrap();
    assert_eq!(first, second);
    assert_ne!(first, [0; 32]);
}

fn project_compute(source: &str) -> [ProjectShaderSource; 1] {
    [ProjectShaderSource {
        surface: None,
        library_key: "project://numbered".to_string(),
        virtual_path: "assets/shaders/numbered.wgsl".to_string(),
        source: source.to_string(),
    }]
}

#[test]
fn project_compute_inputs_are_numbered_in_the_order_of_their_declarations() {
    let project = project_compute(
        "var<storage, read_write> values: array<f32>;
struct Parameters { scale: f32 }
var<uniform> parameters: Parameters;
var source: texture_2d<f32>;

@compute @workgroup_size(1)
fn main() {
    values[0] = parameters.scale * textureLoad(source, vec2<i32>(0), 0).r;
}
",
    );
    let (library, built) =
        build_player_shader_library(&[], &project, &[], &[ShaderBackend::Wgpu], None, &|| false).unwrap();
    let package = acacia_shader::engine::shader_compute_package(built[0].asset.as_ref().unwrap(), &library).unwrap();
    let metadata = package.metadata();
    let bindings = [
        ("values", metadata.storage_buffers()[0].binding),
        ("parameters", metadata.uniform_buffers()[0].binding),
        ("source", metadata.textures()[0].binding),
    ];
    assert_eq!(bindings, [("values", 0), ("parameters", 1), ("source", 2)]);
}

#[test]
fn project_compute_refuses_an_authored_binding_and_says_where_it_is() {
    let project = project_compute(
        "
@group(0) @binding(0) var<storage, read_write> values: array<f32>;

@compute @workgroup_size(1)
fn main() {
    values[0] = 1.0;
}
",
    );
    let error = build_player_shader_library(&[], &project, &[], &[ShaderBackend::Wgpu], None, &|| false)
        .err()
        .expect("an authored binding must be refused")
        .to_string();
    for part in ["assets/shaders/numbered.wgsl", "'values'", "2"] {
        assert!(error.contains(part), "{error:?} does not say {part:?}");
    }
}
