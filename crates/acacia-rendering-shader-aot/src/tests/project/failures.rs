use acacia_core::{AssetId, ShaderBackend};
use acacia_process_supervisor::ProcessRunErrorKind;
use acacia_shader::VariantKey;
use acacia_shader_aot::ShaderLibraryBuildError;

#[cfg(not(target_os = "macos"))]
use crate::project_material_compiler_stamp;
use crate::{
    CompiledAssetOutput, PreviousFailedInput, PreviousProjectMaterialState, ProjectMaterialCompileRequest,
    ProjectMaterialInput, compile_project_materials,
};

use super::fixtures::{
    TempCacheDir, build_previous_from_output, common_helper_wgsl, compute_wgsl, importing_surface_wgsl,
    material_instance_input, material_shader_input, plain_surface_wgsl, sha256, shader_input,
    standalone_material_instance_descriptor, standalone_material_shader_descriptor, standalone_surface_wgsl,
    surface_material_instance_descriptor, surface_material_shader_descriptor,
};

#[test]
fn isolate_failures_keeps_valid_materials_and_omits_first_time_broken_shader() {
    let cache = TempCacheDir::new("isolate-first-time");
    let broken_id = AssetId::new();
    let valid_id = AssetId::new();
    let ms_valid_id = AssetId::new();
    let mi_valid_id = AssetId::new();

    let shaders = vec![
        shader_input(
            broken_id,
            "assets/shaders/broken.wgsl",
            "fn oops( -> f32 {\n    return 1.0;\n}\n",
        ),
        shader_input(valid_id, "assets/shaders/valid.wgsl", standalone_surface_wgsl()),
    ];
    let material_shaders = vec![material_shader_input(
        ms_valid_id,
        "assets/materials/valid.acaciadata",
        &standalone_material_shader_descriptor(valid_id),
    )];
    let material_instances = vec![material_instance_input(
        mi_valid_id,
        "assets/materials/valid_inst.acaciadata",
        &standalone_material_instance_descriptor(ms_valid_id),
    )];
    let previous = PreviousProjectMaterialState::default();

    let output = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &material_shaders,
        material_instances: &material_instances,
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();

    match output.outputs.get(&broken_id) {
        Some(CompiledAssetOutput::Failed {
            source_path,
            message,
            keep_last_good,
            ..
        }) => {
            assert_eq!(source_path, "assets/shaders/broken.wgsl");
            assert!(message.contains("[assets/shaders/broken.wgsl:1]"), "{message}");
            assert!(!keep_last_good);
        }
        other => panic!("expected Failed for broken shader, got {other:?}"),
    }
    assert!(matches!(
        output.outputs.get(&valid_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));
    assert!(matches!(
        output.outputs.get(&ms_valid_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));
    assert!(matches!(
        output.outputs.get(&mi_valid_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));
    assert_eq!(output.shader_library.len(), 1);
    assert!(
        output
            .shader_library
            .package(&VariantKey::new(format!("project://{valid_id}"), Default::default()))
            .is_ok()
    );
}

#[test]
fn isolate_failures_keeps_compatible_last_good_and_skips_unchanged_failures() {
    let cache = TempCacheDir::new("isolate-last-good");
    let common_id = AssetId::new();
    let surface_id = AssetId::new();
    let ms_id = AssetId::new();
    let mi_id = AssetId::new();
    let tex_id = AssetId::new();

    let good_shaders = vec![
        shader_input(common_id, "assets/shaders/common.wgsl", common_helper_wgsl("1.0")),
        shader_input(
            surface_id,
            "assets/shaders/surface.wgsl",
            importing_surface_wgsl("common.wgsl", "base_color"),
        ),
    ];
    let good_ms = vec![material_shader_input(
        ms_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "base_color"),
    )];
    let good_mi = vec![material_instance_input(
        mi_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(ms_id, "base_color", 1.0, tex_id),
    )];

    let empty_prev = PreviousProjectMaterialState::default();
    let baseline = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &good_shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &empty_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    let last_good_state = build_previous_from_output(&baseline, &[common_id, surface_id], &[ms_id], &[mi_id]);

    // Introduce a syntax error in the imported WGSL; last_good stays compatible across the whole chain.
    let mut broken_shaders = good_shaders.clone();
    broken_shaders[0] = shader_input(
        common_id,
        "assets/shaders/common.wgsl",
        "fn tint_scale( -> vec4<f32> { return vec4<f32>(1.0); }\n",
    );
    let broken_run = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &broken_shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &last_good_state,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();

    for id in [surface_id, ms_id, mi_id] {
        assert!(
            matches!(
                broken_run.outputs.get(&id),
                Some(CompiledAssetOutput::Failed {
                    keep_last_good: true,
                    ..
                })
            ),
            "expected keep_last_good=true for {id}, got {:?}",
            broken_run.outputs.get(&id)
        );
    }
    assert_eq!(broken_run.shader_library.len(), 1);

    // Carry both last_good and failed_inputs forward; a second run with the same broken input skips recompilation.
    let mut carried_state = last_good_state.clone();
    for id in [common_id, surface_id, ms_id, mi_id] {
        if let Some(CompiledAssetOutput::Failed {
            source_path,
            message,
            input_sha256,
            ..
        }) = broken_run.outputs.get(&id)
        {
            carried_state.failed_inputs.insert(
                id,
                PreviousFailedInput {
                    input_sha256: *input_sha256,
                    source_path: source_path.clone(),
                    message: message.clone(),
                },
            );
        }
    }
    let unchanged_run = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &broken_shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &carried_state,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(unchanged_run.stats.skipped_unchanged_failures, 4);
    assert_eq!(unchanged_run.stats.shader_backend_compiles, 0);
    assert_eq!(unchanged_run.stats.material_shader_compiles, 0);
    assert_eq!(unchanged_run.stats.material_instance_compiles, 0);
    assert_eq!(unchanged_run.shader_library.len(), 1);
    for id in [surface_id, ms_id, mi_id] {
        assert!(matches!(
            unchanged_run.outputs.get(&id),
            Some(CompiledAssetOutput::Failed {
                keep_last_good: true,
                ..
            })
        ));
    }

    // Fixing the imported WGSL invalidates the cached failure digests and recovers the entire chain.
    let recovered = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &good_shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &carried_state,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(recovered.stats.skipped_unchanged_failures, 0);
    for id in [surface_id, ms_id, mi_id] {
        assert!(matches!(
            recovered.outputs.get(&id),
            Some(CompiledAssetOutput::Ready { .. })
        ));
    }
}

#[test]
fn isolate_failures_drops_last_good_when_upstream_digest_changes() {
    let cache = TempCacheDir::new("incompatible-upstream");
    let common_id = AssetId::new();
    let surface_id = AssetId::new();
    let ms_id = AssetId::new();
    let mi_id = AssetId::new();
    let tex_id = AssetId::new();

    let shaders = vec![
        shader_input(common_id, "assets/shaders/common.wgsl", common_helper_wgsl("1.0")),
        shader_input(
            surface_id,
            "assets/shaders/surface.wgsl",
            importing_surface_wgsl("common.wgsl", "base_color"),
        ),
    ];
    let ms = vec![material_shader_input(
        ms_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "base_color"),
    )];
    let mi = vec![material_instance_input(
        mi_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(ms_id, "base_color", 1.0, tex_id),
    )];

    let empty_prev = PreviousProjectMaterialState::default();
    let baseline = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &ms,
        material_instances: &mi,
        previous: &empty_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    let last_good = build_previous_from_output(&baseline, &[common_id, surface_id], &[ms_id], &[mi_id]);

    // Case 1: WGSL compiles validly to a NEW interface_digest (renamed entry point), breaking MaterialShader.
    let mut renamed_wgsl = shaders.clone();
    renamed_wgsl[1] = shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        importing_surface_wgsl("common.wgsl", "base_color").replace("fs_main", "fs_renamed"),
    );
    let wgsl_break = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &renamed_wgsl,
        material_shaders: &ms,
        material_instances: &mi,
        previous: &last_good,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        wgsl_break.outputs.get(&surface_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));
    assert!(matches!(
        wgsl_break.outputs.get(&ms_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: false,
            ..
        })
    ));
    assert!(matches!(
        wgsl_break.outputs.get(&mi_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: false,
            ..
        })
    ));

    // Case 2: MaterialShader compiles validly to a NEW descriptor_digest
    // (a renamed property, in the WGSL too), breaking MaterialInstance.
    let mut albedo_wgsl = shaders.clone();
    albedo_wgsl[1] = shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        importing_surface_wgsl("common.wgsl", "albedo_color"),
    );
    let updated_ms = vec![material_shader_input(
        ms_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "albedo_color"),
    )];
    let ms_break = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &albedo_wgsl,
        material_shaders: &updated_ms,
        material_instances: &mi,
        previous: &last_good,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        ms_break.outputs.get(&ms_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));
    assert!(matches!(
        ms_break.outputs.get(&mi_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: false,
            ..
        })
    ));

    // Case 3: MaterialInstance typo while WGSL and MaterialShader keep their digests preserves instance last_good.
    let bad_mi = vec![material_instance_input(
        mi_id,
        "assets/materials/surface_inst.acaciadata",
        &surface_material_instance_descriptor(ms_id, "nonexistent_prop", 1.0, tex_id),
    )];
    let mi_typo = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &ms,
        material_instances: &bad_mi,
        previous: &last_good,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        mi_typo.outputs.get(&mi_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: true,
            ..
        })
    ));
}

#[test]
fn strict_mode_aggregates_all_failing_asset_paths_and_messages() {
    let cache = TempCacheDir::new("strict-aggregate");
    let broken_wgsl_id = AssetId::new();
    let valid_wgsl_id = AssetId::new();
    let broken_ms_id = AssetId::new();
    let broken_mi_id = AssetId::new();

    let shaders = vec![
        shader_input(
            broken_wgsl_id,
            "assets/shaders/broken.wgsl",
            "fn bad( -> f32 { return 1.0; }\n",
        ),
        shader_input(valid_wgsl_id, "assets/shaders/valid.wgsl", standalone_surface_wgsl()),
    ];
    let material_shaders = vec![material_shader_input(
        broken_ms_id,
        "assets/materials/bad_shader.acaciadata",
        &surface_material_shader_descriptor(valid_wgsl_id, "wrong_field"),
    )];
    let material_instances = vec![ProjectMaterialInput {
        asset_id: broken_mi_id,
        virtual_path: "assets/materials/bad_instance.acaciadata".to_string(),
        raw_sha256: sha256(b"not-a-binary-value"),
        raw_bytes: b"not-a-binary-value".to_vec(),
    }];
    let previous = PreviousProjectMaterialState::default();

    let error = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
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
    .err()
    .expect("strict mode must fail when any asset fails")
    .to_string();

    assert!(error.contains("assets/shaders/broken.wgsl"), "{error}");
    assert!(error.contains("[assets/shaders/broken.wgsl:1]"), "{error}");
    assert!(error.contains("assets/materials/bad_shader.acaciadata"), "{error}");
    assert!(error.contains("assets/materials/bad_instance.acaciadata"), "{error}");
}

#[test]
fn compute_shaders_are_rejected_when_disallowed_even_after_caching() {
    let cache = TempCacheDir::new("compute-gate");
    let compute_id = AssetId::new();
    let shaders = vec![shader_input(compute_id, "assets/shaders/sim.wgsl", compute_wgsl())];
    let previous = PreviousProjectMaterialState::default();

    // Allowed when allow_compute = true (populates disk cache).
    let allowed = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: true,
        include_editor_only: false,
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
    let CompiledAssetOutput::Ready { bytes, .. } = allowed.outputs.get(&compute_id).unwrap() else {
        panic!("compute shader must be Ready when allow_compute = true");
    };
    assert!(acacia_shader::engine::shader_compute(&acacia_shader::engine::decode_shader(bytes).unwrap()).is_some());

    // Rejected in strict mode when allow_compute = false (even though cached on disk!).
    let strict_err = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .err()
    .expect("compute shader must be rejected when allow_compute = false")
    .to_string();
    assert!(strict_err.contains("acacia-compute"), "{strict_err}");
    assert!(strict_err.contains(&format!("project://{compute_id}")), "{strict_err}");
    assert!(strict_err.contains("assets/shaders/sim.wgsl"), "{strict_err}");

    // Also rejected in isolate_failures mode and never preserves a compute last_good.
    let compute_prev = build_previous_from_output(&allowed, &[compute_id], &[], &[]);
    let isolated = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &[],
        material_instances: &[],
        previous: &compute_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        isolated.outputs.get(&compute_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: false,
            message,
            ..
        }) if message.contains("acacia-compute")
    ));
    assert!(isolated.shader_library.is_empty());
}

#[test]
fn cancellation_aborts_even_when_isolate_failures_is_true() {
    let cache = TempCacheDir::new("cancel");
    let shaders = vec![shader_input(
        AssetId::new(),
        "assets/shaders/valid.wgsl",
        standalone_surface_wgsl(),
    )];
    let previous = PreviousProjectMaterialState::default();
    let error = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| true,
    })
    .err()
    .expect("cancellation must abort");
    assert!(matches!(
        error,
        ShaderLibraryBuildError::Process(process) if process.kind == ProcessRunErrorKind::Canceled
    ));
}

#[test]
fn isolate_failures_handles_material_shader_typo_and_backend_last_good_checks() {
    let cache = TempCacheDir::new("ms-typo-and-backends");
    let surface_id = AssetId::new();
    let ms_id = AssetId::new();
    let mi_id = AssetId::new();

    let shaders = vec![shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        standalone_surface_wgsl(),
    )];
    let good_ms = vec![material_shader_input(
        ms_id,
        "assets/materials/surface.acaciadata",
        &standalone_material_shader_descriptor(surface_id),
    )];
    let good_mi = vec![material_instance_input(
        mi_id,
        "assets/materials/surface_inst.acaciadata",
        &standalone_material_instance_descriptor(ms_id),
    )];
    let empty_prev = PreviousProjectMaterialState::default();

    let baseline = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash, ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &empty_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    let last_good = build_previous_from_output(&baseline, &[surface_id], &[ms_id], &[mi_id]);

    // Typo in MaterialShader while WGSL is unchanged preserves last_good for both MaterialShader and MaterialInstance.
    let bad_ms = vec![material_shader_input(
        ms_id,
        "assets/materials/surface.acaciadata",
        &surface_material_shader_descriptor(surface_id, "missing_field"),
    )];
    let typo_run = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash, ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &bad_ms,
        material_instances: &good_mi,
        previous: &last_good,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        typo_run.outputs.get(&ms_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: true,
            ..
        })
    ));
    assert!(matches!(
        typo_run.outputs.get(&mi_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: true,
            ..
        })
    ));

    // When a broken WGSL requests a backend subset of last_good ([Ash] from [Ash, Wgpu]), last_good stays compatible.
    let broken_shaders = vec![shader_input(
        surface_id,
        "assets/shaders/surface.wgsl",
        "fn broken( -> f32 { return 0.0; }\n",
    )];
    let subset_last_good = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &broken_shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &last_good,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        subset_last_good.outputs.get(&surface_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: true,
            ..
        })
    ));
    let key = VariantKey::new(format!("project://{surface_id}"), Default::default());
    let preserved_pkg = subset_last_good.shader_library.package(&key).unwrap();
    assert_eq!(preserved_pkg.artifacts().len(), 1);
    assert!(preserved_pkg.artifact(acacia_rhi::BackendId::VULKAN).is_some());

    // When last_good only holds Wgpu, requesting Ash drops last_good instead of publishing an incomplete package.
    let wgpu_only = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &empty_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    let wgpu_prev = build_previous_from_output(&wgpu_only, &[surface_id], &[ms_id], &[mi_id]);
    let missing_backend = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Ash],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &broken_shaders,
        material_shaders: &good_ms,
        material_instances: &good_mi,
        previous: &wgpu_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        missing_backend.outputs.get(&surface_id),
        Some(CompiledAssetOutput::Failed {
            keep_last_good: false,
            ..
        })
    ));
    assert!(missing_backend.shader_library.is_empty());
}

#[test]
fn missing_import_recovers_when_file_is_added_and_reserved_namespace_is_isolated() {
    let cache = TempCacheDir::new("missing-import-recover");
    let root_id = AssetId::new();
    let helper_id = AssetId::new();
    let reserved_id = AssetId::new();
    let valid_id = AssetId::new();

    let missing_root = shader_input(
        root_id,
        "assets/shaders/root.wgsl",
        plain_surface_wgsl(Some("helper.wgsl")),
    );
    let reserved = shader_input(reserved_id, "@acacia/custom.wgsl", plain_surface_wgsl(None));
    let valid = shader_input(valid_id, "assets/shaders/valid.wgsl", plain_surface_wgsl(None));

    let empty_prev = PreviousProjectMaterialState::default();
    let first = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &[missing_root.clone(), reserved.clone(), valid.clone()],
        material_shaders: &[],
        material_instances: &[],
        previous: &empty_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        first.outputs.get(&root_id),
        Some(CompiledAssetOutput::Failed { message, .. }) if message.contains("does not name a project .wgsl asset")
    ));
    assert!(matches!(
        first.outputs.get(&reserved_id),
        Some(CompiledAssetOutput::Failed { message, .. }) if message.contains("reserved")
    ));
    assert!(matches!(
        first.outputs.get(&valid_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));

    let failed_prev = build_previous_from_output(&first, &[root_id, reserved_id, valid_id], &[], &[]);
    let second = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &[missing_root.clone(), reserved, valid.clone()],
        material_shaders: &[],
        material_instances: &[],
        previous: &failed_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert_eq!(second.stats.skipped_unchanged_failures, 2);

    // Adding the missing helper recovers root_id cleanly.
    let helper = shader_input(helper_id, "assets/shaders/helper.wgsl", common_helper_wgsl("1.0"));
    let recovered = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: true,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &[missing_root, helper, valid],
        material_shaders: &[],
        material_instances: &[],
        previous: &failed_prev,
        deadline: None,
        should_cancel: &|| false,
    })
    .unwrap();
    assert!(matches!(
        recovered.outputs.get(&root_id),
        Some(CompiledAssetOutput::Ready { .. })
    ));
    assert!(matches!(
        recovered.outputs.get(&helper_id),
        Some(CompiledAssetOutput::BuildOnly { .. })
    ));
}

#[test]
fn duplicate_backends_and_duplicate_asset_ids_are_rejected() {
    let cache = TempCacheDir::new("duplicate-inputs");
    let id = AssetId::new();
    let previous = PreviousProjectMaterialState::default();

    let dup_backends = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu, ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &[],
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    });
    assert!(dup_backends.is_err());

    let dup_ids = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Wgpu],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: &[
            shader_input(id, "assets/shaders/a.wgsl", standalone_surface_wgsl()),
            shader_input(id, "assets/shaders/b.wgsl", standalone_surface_wgsl()),
        ],
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    });
    assert!(dup_ids.is_err());
}

#[test]
#[cfg(not(target_os = "macos"))]
fn non_macos_metal_allows_include_only_and_rejects_runnable_shaders() {
    let cache = TempCacheDir::new("non-macos-metal");
    let helper_id = AssetId::new();
    let runnable_id = AssetId::new();
    let helper = shader_input(helper_id, "assets/shaders/helper.wgsl", common_helper_wgsl("1.0"));
    let runnable = shader_input(runnable_id, "assets/shaders/surface.wgsl", plain_surface_wgsl(None));
    let previous = PreviousProjectMaterialState::default();

    let helper_stamp = project_material_compiler_stamp(
        &[ShaderBackend::Metal],
        false,
        false,
        None,
        &[(helper_id, "assets/shaders/helper.wgsl", helper.source_sha256)],
    )
    .expect("include-only Metal stamp must succeed off macOS");
    let include_only = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Metal],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: false,
        surface_contracts: None,
        shaders: std::slice::from_ref(&helper),
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .expect("include-only project must succeed for Metal off macOS");
    assert_eq!(include_only.compilation_stamp, helper_stamp);
    assert!(matches!(
        include_only.outputs.get(&helper_id),
        Some(CompiledAssetOutput::BuildOnly { .. })
    ));

    let error = compile_project_materials(&ProjectMaterialCompileRequest {
        cache_dir: cache.path(),
        backends: &[ShaderBackend::Metal],
        allow_compute: false,
        include_editor_only: false,
        isolate_failures: true,
        surface_contracts: None,
        shaders: &[helper, runnable],
        material_shaders: &[],
        material_instances: &[],
        previous: &previous,
        deadline: None,
        should_cancel: &|| false,
    })
    .err()
    .expect("runnable Metal shader must fail off macOS")
    .to_string();
    assert!(error.contains("Metal"), "{error}");
    assert!(error.contains("xcrun"), "{error}");
}
