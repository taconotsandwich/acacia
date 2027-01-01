mod failures;
mod fixtures;
mod surfaces;

use std::collections::BTreeMap;
use std::fs;

use acacia_core::{AssetId, ShaderBackend};
use acacia_render::material::{MaterialInstance, MaterialShader};
use acacia_rhi::BackendId;
use acacia_shader::VariantKey;
use acacia_shader_aot::{ProjectShaderSource, compile_prepared_variant, compose_project_shader, prepare_variant};

use crate::{
    CompiledAssetOutput, PreviousProjectMaterialState, ProjectMaterialCompileRequest, ProjectMaterialCompileStats,
    compile_project_materials, declare_material_inputs, project_material_compiler_stamp,
};
use fixtures::{
    TempCacheDir, collect_cache_files, common_helper_wgsl, importing_surface_wgsl, material_instance_input,
    material_shader_input, plain_surface_wgsl, shader_input, standalone_material_instance_descriptor,
    standalone_material_shader_descriptor, standalone_surface_wgsl, surface_material_instance_descriptor,
    surface_material_shader_descriptor,
};

#[test]
fn end_to_end_compile_populates_cache_and_second_call_compiles_nothing() {
    let cache = TempCacheDir::new("e2e-wgpu-ash");
    let common_id = AssetId::new();
    let surface_id = AssetId::new();
    let mat_shader_id = AssetId::new();
    let mat_inst_id = AssetId::new();
    let texture_id = AssetId::new();

    let shaders = vec![
        shader_input(common_id, "assets/shaders/common.wgsl", common_helper_wgsl("1.0")),
        shader_input(
            surface_id,
            "assets/shaders/surface.wgsl",
            importing_surface_wgsl("common.wgsl", "base_color"),
        ),
    ];
    let material_shaders = vec![material_shader_input(
        mat_shader_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "base_color"),
    )];
    let material_instances = vec![material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(mat_shader_id, "base_color", 2.0, texture_id),
    )];

    let backends = [ShaderBackend::Ash, ShaderBackend::Wgpu];
    let previous = PreviousProjectMaterialState::default();
    let request = ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &backends,
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    };

    let first = compile_project_materials(&request).unwrap();
    assert_eq!(first.stats.shader_backend_compiles, 2);
    assert_eq!(first.stats.shader_backend_cache_hits, 0);
    assert_eq!(first.stats.material_shader_compiles, 1);
    assert_eq!(first.stats.material_shader_cache_hits, 0);
    assert_eq!(first.stats.material_instance_compiles, 1);
    assert_eq!(first.stats.material_instance_cache_hits, 0);

    assert!(matches!(
        first.outputs.get(&common_id),
        Some(CompiledAssetOutput::BuildOnly { .. })
    ));
    let CompiledAssetOutput::Ready {
        bytes: shader_bytes,
        dependencies: shader_deps,
        ..
    } = first.outputs.get(&surface_id).unwrap()
    else {
        panic!("surface shader must be Ready");
    };
    assert!(shader_deps.is_empty());
    let decoded_shader = acacia_shader::engine::decode_shader(shader_bytes).unwrap();
    assert_eq!(
        acacia_shader::engine::shader_key(&decoded_shader).shader,
        format!("project://{surface_id}")
    );
    let package = first
        .shader_library
        .package(acacia_shader::engine::shader_key(&decoded_shader))
        .unwrap();
    assert!(package.artifact(BackendId::WGPU).is_some());
    assert!(package.artifact(BackendId::VULKAN).is_some());
    assert_eq!(first.shader_library.len(), 1);

    // Verify combined single-backend package matches direct multi-backend compilation identically.
    let mut direct_imports = BTreeMap::new();
    direct_imports.insert("assets/shaders/common.wgsl".to_string(), shaders[0].source.clone());
    direct_imports.insert("assets/shaders/surface.wgsl".to_string(), shaders[1].source.clone());
    let direct_source = declare_material_inputs(
        &surface_material_shader_descriptor(surface_id, "base_color"),
        &ProjectShaderSource {
            surface: None,
            library_key: format!("project://{surface_id}"),
            virtual_path: "assets/shaders/surface.wgsl".to_string(),
            source: shaders[1].source.clone(),
        },
        &direct_imports,
    )
    .unwrap();
    let direct_prepared = prepare_variant(compose_project_shader(&direct_source, &direct_imports).unwrap()).unwrap();
    let direct_package = compile_prepared_variant(&direct_prepared, &backends, None, &|| false).unwrap();
    assert_eq!(package, &direct_package);

    let CompiledAssetOutput::Ready {
        bytes: ms_bytes,
        dependencies: ms_deps,
        ..
    } = first.outputs.get(&mat_shader_id).unwrap()
    else {
        panic!("material shader must be Ready");
    };
    assert_eq!(ms_deps, &vec![surface_id]);
    let decoded_ms: MaterialShader =
        acacia_binary::from_value(acacia_binary::binary_value::decode(ms_bytes).unwrap()).unwrap();
    assert_eq!(decoded_ms.shader.id(), surface_id);
    assert_ne!(decoded_ms.descriptor_digest, [0; 32]);

    let CompiledAssetOutput::Ready {
        bytes: mi_bytes,
        dependencies: mi_deps,
        ..
    } = first.outputs.get(&mat_inst_id).unwrap()
    else {
        panic!("material instance must be Ready");
    };
    assert!(mi_deps.contains(&mat_shader_id));
    assert!(mi_deps.contains(&texture_id));
    let decoded_mi: MaterialInstance =
        acacia_binary::from_value(acacia_binary::binary_value::decode(mi_bytes).unwrap()).unwrap();
    assert_eq!(
        acacia_render::engine::material_instance_shader_descriptor_digest(&decoded_mi),
        decoded_ms.descriptor_digest
    );
    assert_eq!(
        acacia_render::engine::material_instance_uniform_words(&decoded_mi)[4],
        2.0f32.to_bits()
    );

    let stamp_inputs = [
        (common_id, "assets/shaders/common.wgsl", shaders[0].source_sha256),
        (surface_id, "assets/shaders/surface.wgsl", shaders[1].source_sha256),
        (
            mat_shader_id,
            "assets/materials/surface.acaciadata",
            material_shaders[0].raw_sha256,
        ),
        (
            mat_inst_id,
            "assets/materials/surface_inst.acaciadata",
            material_instances[0].raw_sha256,
        ),
    ];
    let expected_stamp = project_material_compiler_stamp(&backends, false, true, None, &stamp_inputs).unwrap();
    assert_eq!(first.compilation_stamp, expected_stamp);

    // Second identical call hits disk cache with zero compiles.
    let second = compile_project_materials(&request).unwrap();
    assert_eq!(second.stats.shader_backend_compiles, 0);
    assert_eq!(second.stats.shader_backend_cache_hits, 2);
    assert_eq!(second.stats.material_shader_compiles, 0);
    assert_eq!(second.stats.material_shader_cache_hits, 1);
    assert_eq!(second.stats.material_instance_compiles, 0);
    assert_eq!(second.stats.material_instance_cache_hits, 1);
    assert_eq!(second.outputs, first.outputs);
    assert_eq!(second.compilation_stamp, first.compilation_stamp);
    assert_eq!(
        second.shader_library.encode().unwrap(),
        first.shader_library.encode().unwrap()
    );
}

#[test]
fn editing_imported_wgsl_recompiles_only_importers_and_their_materials() {
    let cache = TempCacheDir::new("edit-import");
    let shared_id = AssetId::new();
    let importer_id = AssetId::new();
    let unrelated_id = AssetId::new();
    let ms_imp_id = AssetId::new();
    let ms_unrel_id = AssetId::new();
    let mi_imp_id = AssetId::new();
    let mi_unrel_id = AssetId::new();
    let tex_id = AssetId::new();

    let mut shaders = vec![
        shader_input(shared_id, "assets/shaders/shared.wgsl", common_helper_wgsl("1.0")),
        shader_input(
            importer_id,
            "assets/shaders/importer.wgsl",
            importing_surface_wgsl("shared.wgsl", "base_color"),
        ),
        shader_input(unrelated_id, "assets/shaders/unrelated.wgsl", standalone_surface_wgsl()),
    ];
    let material_shaders = vec![
        material_shader_input(
            ms_imp_id,
            "assets/materials/imp.acaciadata",
            &surface_material_shader_descriptor(importer_id, "base_color"),
        ),
        material_shader_input(
            ms_unrel_id,
            "assets/materials/unrel.acaciadata",
            &standalone_material_shader_descriptor(unrelated_id),
        ),
    ];
    let material_instances = vec![
        material_instance_input(
            mi_imp_id,
            "assets/materials/imp_inst.acaciadata",
            &surface_material_instance_descriptor(ms_imp_id, "base_color", 1.0, tex_id),
        ),
        material_instance_input(
            mi_unrel_id,
            "assets/materials/unrel_inst.acaciadata",
            &standalone_material_instance_descriptor(ms_unrel_id),
        ),
    ];

    let backends = [ShaderBackend::Ash, ShaderBackend::Wgpu];
    let previous = PreviousProjectMaterialState::default();
    let first = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &backends,
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(first.stats.shader_backend_compiles, 4);
    assert_eq!(first.stats.material_shader_compiles, 2);
    assert_eq!(first.stats.material_instance_compiles, 2);

    // Edit the imported helper; only the importing shader and its materials recompile.
    shaders[0] = shader_input(shared_id, "assets/shaders/shared.wgsl", common_helper_wgsl("0.5"));
    let second = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &backends,
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(second.stats.shader_backend_compiles, 2);
    assert_eq!(second.stats.shader_backend_cache_hits, 2);
    assert_eq!(second.stats.material_shader_compiles, 1);
    assert_eq!(second.stats.material_shader_cache_hits, 1);
    assert_eq!(second.stats.material_instance_compiles, 1);
    assert_eq!(second.stats.material_instance_cache_hits, 1);
    assert_eq!(second.outputs.get(&unrelated_id), first.outputs.get(&unrelated_id));
    assert_eq!(second.outputs.get(&ms_unrel_id), first.outputs.get(&ms_unrel_id));
    assert_eq!(second.outputs.get(&mi_unrel_id), first.outputs.get(&mi_unrel_id));
}

#[test]
fn editing_material_instance_compiles_only_that_instance() {
    let cache = TempCacheDir::new("edit-instance");
    let common_id = AssetId::new();
    let surface_id = AssetId::new();
    let mat_shader_id = AssetId::new();
    let mat_inst_id = AssetId::new();
    let tex_id = AssetId::new();

    let shaders = vec![
        shader_input(common_id, "assets/shaders/common.wgsl", common_helper_wgsl("1.0")),
        shader_input(
            surface_id,
            "assets/shaders/surface.wgsl",
            importing_surface_wgsl("common.wgsl", "base_color"),
        ),
    ];
    let material_shaders = vec![material_shader_input(
        mat_shader_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "base_color"),
    )];
    let mut material_instances = vec![material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(mat_shader_id, "base_color", 1.0, tex_id),
    )];

    let backends = [ShaderBackend::Ash, ShaderBackend::Wgpu];
    let previous = PreviousProjectMaterialState::default();
    let first = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &backends,
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(first.stats.shader_backend_compiles, 2);

    material_instances[0] = material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(mat_shader_id, "base_color", 3.5, tex_id),
    );
    let second = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &backends,
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(second.stats.shader_backend_compiles, 0);
    assert_eq!(second.stats.shader_backend_cache_hits, 2);
    assert_eq!(second.stats.material_shader_compiles, 0);
    assert_eq!(second.stats.material_shader_cache_hits, 1);
    assert_eq!(second.stats.material_instance_compiles, 1);
    assert_eq!(second.stats.material_instance_cache_hits, 0);
    assert_eq!(
        second.shader_library.encode().unwrap(),
        first.shader_library.encode().unwrap()
    );
}

#[test]
fn backend_subset_reuses_shared_backend_cache_entries() {
    let cache = TempCacheDir::new("backend-subset");
    let surface_id = AssetId::new();
    let mat_shader_id = AssetId::new();
    let mat_inst_id = AssetId::new();

    let shaders = vec![shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        standalone_surface_wgsl(),
    )];
    let material_shaders = vec![material_shader_input(
        mat_shader_id,
        "assets/materials/surface.acaciadata",
        &standalone_material_shader_descriptor(surface_id),
    )];
    let material_instances = vec![material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &standalone_material_instance_descriptor(mat_shader_id),
    )];
    let previous = PreviousProjectMaterialState::default();

    let both = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash, ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(both.stats.shader_backend_compiles, 2);

    let ash_only = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(ash_only.stats.shader_backend_compiles, 0);
    assert_eq!(ash_only.stats.shader_backend_cache_hits, 1);
    assert_eq!(ash_only.stats.material_shader_compiles, 0);
    assert_eq!(ash_only.stats.material_shader_cache_hits, 1);
    assert_eq!(ash_only.stats.material_instance_compiles, 0);
    assert_eq!(ash_only.stats.material_instance_cache_hits, 1);

    let key = VariantKey::new(format!("project://{surface_id}"), Default::default());
    let package = ash_only.shader_library.package(&key).unwrap();
    assert_eq!(package.artifacts().len(), 1);
    assert!(package.artifact(BackendId::VULKAN).is_some());
    assert!(package.artifact(BackendId::WGPU).is_none());
}

#[test]
#[cfg(target_os = "macos")]
fn metal_compile_caches_and_reuses_entries_across_backend_subsets() {
    let cache = TempCacheDir::new("metal-subset");
    let common_id = AssetId::new();
    let surface_id = AssetId::new();
    let mat_shader_id = AssetId::new();
    let mat_inst_id = AssetId::new();
    let tex_id = AssetId::new();

    let shaders = vec![
        shader_input(common_id, "assets/shaders/common.wgsl", common_helper_wgsl("1.0")),
        shader_input(
            surface_id,
            "assets/shaders/surface.wgsl",
            importing_surface_wgsl("common.wgsl", "base_color"),
        ),
    ];
    let material_shaders = vec![material_shader_input(
        mat_shader_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "base_color"),
    )];
    let material_instances = vec![material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(mat_shader_id, "base_color", 1.5, tex_id),
    )];
    let previous = PreviousProjectMaterialState::default();

    let editor = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Metal, ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(editor.stats.shader_backend_compiles, 2);
    let key = VariantKey::new(format!("project://{surface_id}"), Default::default());
    let editor_pkg = editor.shader_library.package(&key).unwrap();
    assert!(editor_pkg.artifact(BackendId::METAL).is_some());
    assert!(editor_pkg.artifact(BackendId::WGPU).is_some());
    assert!(
        !editor_pkg
            .artifact(BackendId::METAL)
            .unwrap()
            .artifact
            .payload
            .is_empty()
    );

    // Client macOS build requests only Metal and hits the persisted cache with zero xcrun calls.
    let client = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Metal],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(client.stats.shader_backend_compiles, 0);
    assert_eq!(client.stats.shader_backend_cache_hits, 1);
    assert_eq!(client.stats.material_shader_compiles, 0);
    assert_eq!(client.stats.material_shader_cache_hits, 1);
    assert_eq!(client.stats.material_instance_compiles, 0);
    assert_eq!(client.stats.material_instance_cache_hits, 1);

    let client_pkg = client.shader_library.package(&key).unwrap();
    assert_eq!(client_pkg.artifacts().len(), 1);
    let metal_artifact = client_pkg.artifact(BackendId::METAL).unwrap();
    assert!(!metal_artifact.artifact.payload.is_empty());
    assert_eq!(
        metal_artifact.artifact.payload,
        editor_pkg.artifact(BackendId::METAL).unwrap().artifact.payload
    );
}

#[test]
fn corrupt_and_truncated_cache_files_are_discarded_and_rebuilt() {
    let cache = TempCacheDir::new("corrupt-cache");
    let surface_id = AssetId::new();
    let mat_shader_id = AssetId::new();
    let mat_inst_id = AssetId::new();

    let shaders = vec![shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        standalone_surface_wgsl(),
    )];
    let material_shaders = vec![material_shader_input(
        mat_shader_id,
        "assets/materials/surface.acaciadata",
        &standalone_material_shader_descriptor(surface_id),
    )];
    let material_instances = vec![material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &standalone_material_instance_descriptor(mat_shader_id),
    )];
    let previous = PreviousProjectMaterialState::default();
    let request = ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    };

    let baseline = compile_project_materials(&request).unwrap();

    let mut shader_files = Vec::new();
    collect_cache_files(&cache.path().join("shaders"), &mut shader_files);
    assert_eq!(shader_files.len(), 1);
    let mut corrupted = fs::read(&shader_files[0]).unwrap();
    let mid = corrupted.len() / 2;
    corrupted[mid] ^= 0x55;
    fs::write(&shader_files[0], corrupted).unwrap();

    let mut ms_files = Vec::new();
    collect_cache_files(&cache.path().join("material-shaders"), &mut ms_files);
    assert_eq!(ms_files.len(), 1);
    fs::write(&ms_files[0], b"truncated").unwrap();

    let mut mi_files = Vec::new();
    collect_cache_files(&cache.path().join("material-instances"), &mut mi_files);
    assert_eq!(mi_files.len(), 1);
    let mut bad_magic = fs::read(&mi_files[0]).unwrap();
    bad_magic[0] = b'X';
    fs::write(&mi_files[0], bad_magic).unwrap();

    let rebuilt = compile_project_materials(&request).unwrap();
    assert_eq!(rebuilt.stats.shader_backend_compiles, 1);
    assert_eq!(rebuilt.stats.shader_backend_cache_hits, 0);
    assert_eq!(rebuilt.stats.material_shader_compiles, 1);
    assert_eq!(rebuilt.stats.material_shader_cache_hits, 0);
    assert_eq!(rebuilt.stats.material_instance_compiles, 1);
    assert_eq!(rebuilt.stats.material_instance_cache_hits, 0);
    assert_eq!(rebuilt.outputs, baseline.outputs);

    let after_rebuild = compile_project_materials(&request).unwrap();
    assert_eq!(after_rebuild.stats.shader_backend_compiles, 0);
    assert_eq!(after_rebuild.stats.shader_backend_cache_hits, 1);
    assert_eq!(after_rebuild.stats.material_shader_compiles, 0);
    assert_eq!(after_rebuild.stats.material_shader_cache_hits, 1);
    assert_eq!(after_rebuild.stats.material_instance_compiles, 0);
    assert_eq!(after_rebuild.stats.material_instance_cache_hits, 1);
}

#[test]
fn server_empty_backends_marks_all_assets_build_only_and_stamp_is_order_independent() {
    let cache = TempCacheDir::new("server-build-only");
    let surface_id = AssetId::new();
    let mat_shader_id = AssetId::new();
    let mat_inst_id = AssetId::new();

    let shaders = vec![shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        standalone_surface_wgsl(),
    )];
    let material_shaders = vec![material_shader_input(
        mat_shader_id,
        "assets/materials/surface.acaciadata",
        &standalone_material_shader_descriptor(surface_id),
    )];
    let material_instances = vec![material_instance_input(
        mat_inst_id,
        "assets/materials/surface_inst.acaciadata",
        &standalone_material_instance_descriptor(mat_shader_id),
    )];
    let previous = PreviousProjectMaterialState::default();

    let server = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(server.shader_library.is_empty());
    assert_eq!(server.stats, ProjectMaterialCompileStats::default());
    for id in [surface_id, mat_shader_id, mat_inst_id] {
        assert!(matches!(
            server.outputs.get(&id),
            Some(CompiledAssetOutput::BuildOnly { .. })
        ));
    }

    let inputs_a = [
        (surface_id, "assets/shaders/surface.wgsl", shaders[0].source_sha256),
        (
            mat_shader_id,
            "assets/materials/surface.acaciadata",
            material_shaders[0].raw_sha256,
        ),
    ];
    let inputs_b = [inputs_a[1], inputs_a[0]];
    let stamp_1 = project_material_compiler_stamp(
        &[ShaderBackend::Wgpu, ShaderBackend::Ash],
        false,
        false,
        None,
        &inputs_a,
    )
    .unwrap();
    let stamp_2 = project_material_compiler_stamp(
        &[ShaderBackend::Ash, ShaderBackend::Wgpu],
        false,
        false,
        None,
        &inputs_b,
    )
    .unwrap();
    assert_eq!(stamp_1, stamp_2);
    assert_ne!(
        stamp_1,
        project_material_compiler_stamp(&[ShaderBackend::Ash, ShaderBackend::Wgpu], true, false, None, &inputs_a)
            .unwrap()
    );
    assert_ne!(
        stamp_1,
        project_material_compiler_stamp(&[ShaderBackend::Ash, ShaderBackend::Wgpu], false, true, None, &inputs_a)
            .unwrap()
    );
}

#[test]
fn parallel_compilation_handles_multiple_dirty_shaders_deterministically() {
    let cache = TempCacheDir::new("parallel-shaders");
    let shaders: Vec<_> = (0..4)
        .map(|index| {
            shader_input(
                AssetId::new(),
                &format!("assets/shaders/parallel_{index}.wgsl"),
                plain_surface_wgsl(None),
            )
        })
        .collect();
    let previous = PreviousProjectMaterialState::default();
    let output = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash, ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(output.shader_library.len(), 4);
    assert_eq!(output.stats.shader_backend_compiles, 8);
    assert_eq!(output.stats.shader_backend_cache_hits, 0);
}

#[test]
fn multi_hop_import_chain_invalidates_root_and_downstream_materials() {
    let cache = TempCacheDir::new("multi-hop-import");
    let leaf_id = AssetId::new();
    let mid_id = AssetId::new();
    let root_id = AssetId::new();
    let ms_id = AssetId::new();
    let mi_id = AssetId::new();
    let tex_id = AssetId::new();

    let mut shaders = vec![
        shader_input(
            leaf_id,
            "assets/shaders/leaf.wgsl",
            "fn leaf_factor() -> f32 { return 1.0; }\n",
        ),
        shader_input(
            mid_id,
            "assets/shaders/mid.wgsl",
            "#import \"leaf.wgsl\"\nfn tint_scale(color: vec4<f32>) -> vec4<f32> { return color * leaf_factor(); }\n",
        ),
        shader_input(
            root_id,
            "assets/shaders/root.wgsl",
            importing_surface_wgsl("mid.wgsl", "base_color"),
        ),
    ];
    let material_shaders = vec![material_shader_input(
        ms_id,
        "assets/materials/root.acaciadata",
        &surface_material_shader_descriptor(root_id, "base_color"),
    )];
    let material_instances = vec![material_instance_input(
        mi_id,
        "assets/materials/root_inst.acaciadata",
        &surface_material_instance_descriptor(ms_id, "base_color", 1.0, tex_id),
    )];
    let previous = PreviousProjectMaterialState::default();

    let first = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        first.outputs.get(&leaf_id),
        Some(CompiledAssetOutput::BuildOnly { .. })
    ));
    assert!(matches!(
        first.outputs.get(&mid_id),
        Some(CompiledAssetOutput::BuildOnly { .. })
    ));
    assert_eq!(first.stats.shader_backend_compiles, 1);

    shaders[0] = shader_input(
        leaf_id,
        "assets/shaders/leaf.wgsl",
        "fn leaf_factor() -> f32 { return 0.25; }\n",
    );
    let second = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(second.stats.shader_backend_compiles, 1);
    assert_eq!(second.stats.material_shader_compiles, 1);
    assert_eq!(second.stats.material_instance_compiles, 1);
    assert_ne!(second.outputs.get(&root_id), first.outputs.get(&root_id));
}
