use acacia_asset::{
    AssetKey, CompiledOutput, CompiledOutputState, ImportActionIdentity, ImportAssetDependency, ImportManifest,
    ImportPrimaryInput, ImportRecord, ImportRole, ImportTarget, ImporterActionIdentity, ImporterImplementation,
    ImporterSettings, ManifestOutput, hash_bytes,
};
use acacia_core::{AssetId, ShaderBackend};
use acacia_project::manifest::ProjectKind;

use super::{
    MATERIAL_INSTANCE_TYPE_NAME, MATERIAL_SHADER_TYPE_NAME, SHADER_TYPE_NAME, diff_root_compiled_diagnostics,
    resolve_target_backends, root_compiled_asset_diagnostics,
};

fn target(platform: &str, role: ImportRole) -> ImportTarget {
    ImportTarget::for_role(platform, role).expect("valid target")
}

#[test]
fn target_backend_resolution_matches_platform_role_and_project_kind_table() {
    assert_eq!(
        resolve_target_backends(&target("macos", ImportRole::Editor), ProjectKind::Runtime, true),
        vec![ShaderBackend::Metal, ShaderBackend::Wgpu]
    );
    assert_eq!(
        resolve_target_backends(&target("macos", ImportRole::Client), ProjectKind::Runtime, true),
        vec![ShaderBackend::Metal]
    );
    assert_eq!(
        resolve_target_backends(&target("macos", ImportRole::Client), ProjectKind::Tool, true),
        vec![ShaderBackend::Metal, ShaderBackend::Wgpu]
    );
    for desktop in ["windows", "linux", "steamos", "fedora", "ubuntu"] {
        assert_eq!(
            resolve_target_backends(&target(desktop, ImportRole::Editor), ProjectKind::Runtime, true),
            vec![ShaderBackend::Ash, ShaderBackend::Wgpu],
            "editor on {desktop}"
        );
        assert_eq!(
            resolve_target_backends(&target(desktop, ImportRole::Client), ProjectKind::Runtime, true),
            vec![ShaderBackend::Ash],
            "client runtime on {desktop}"
        );
        assert_eq!(
            resolve_target_backends(&target(desktop, ImportRole::Client), ProjectKind::Tool, true),
            vec![ShaderBackend::Ash, ShaderBackend::Wgpu],
            "client tool on {desktop}"
        );
    }
    for wgpu_only in ["android", "ios", "ios-sim", "web"] {
        assert_eq!(
            resolve_target_backends(&target(wgpu_only, ImportRole::Client), ProjectKind::Runtime, true),
            vec![ShaderBackend::Wgpu],
            "client runtime on {wgpu_only}"
        );
        assert_eq!(
            resolve_target_backends(&target(wgpu_only, ImportRole::Client), ProjectKind::Tool, true),
            vec![ShaderBackend::Wgpu],
            "client tool on {wgpu_only}"
        );
    }
    assert!(resolve_target_backends(&target("macos", ImportRole::Server), ProjectKind::Runtime, true).is_empty());
    assert!(resolve_target_backends(&target("linux", ImportRole::Server), ProjectKind::Runtime, true).is_empty());
    assert!(resolve_target_backends(&target("macos", ImportRole::Editor), ProjectKind::Runtime, false).is_empty());
}

fn manifest_record(
    target: &ImportTarget,
    asset_id: AssetId,
    path: &str,
    type_name: &str,
    deps: &[AssetId],
) -> ImportRecord {
    let key = AssetKey::project(path).expect("project asset key");
    let primary = ImportPrimaryInput::new(asset_id, key, hash_bytes(path.as_bytes())).expect("primary input");
    let importer = ImporterActionIdentity::new(
        "test",
        "v1",
        "stage1",
        "acacia-core",
        "acacia-test",
        ImporterImplementation::BuiltIn,
    )
    .expect("importer identity");
    let asset_deps = deps
        .iter()
        .map(|dep_id| ImportAssetDependency::new(*dep_id, None, Vec::new()).expect("asset dependency"))
        .collect();
    let action = ImportActionIdentity::new(
        primary,
        Vec::new(),
        asset_deps,
        ImporterSettings::empty(),
        target.clone(),
        importer,
    )
    .expect("import action");
    ImportRecord {
        action,
        outputs: vec![ManifestOutput {
            asset_id,
            subasset: None,
            type_name: type_name.to_owned(),
            object_sha256: hash_bytes(format!("raw-{asset_id}").as_bytes()),
            dependencies: deps.to_vec(),
            references: Vec::new(),
        }],
    }
}

#[test]
fn root_diagnostics_suppress_downstream_shader_and_material_cascades_and_diff_changes() {
    let tgt = target("linux", ImportRole::Editor);
    let common_id = AssetId::new();
    let surface_id = AssetId::new();
    let ms_id = AssetId::new();
    let mi_id = AssetId::new();
    let unrelated_shader_id = AssetId::new();

    let mut manifest = ImportManifest::new(tgt.clone());
    manifest
        .upsert(manifest_record(
            &tgt,
            common_id,
            "assets/shaders/common.wgsl",
            SHADER_TYPE_NAME,
            &[],
        ))
        .unwrap();
    manifest
        .upsert(manifest_record(
            &tgt,
            surface_id,
            "assets/shaders/surface.wgsl",
            SHADER_TYPE_NAME,
            &[],
        ))
        .unwrap();
    manifest
        .upsert(manifest_record(
            &tgt,
            ms_id,
            "assets/materials/surface.acaciadata",
            MATERIAL_SHADER_TYPE_NAME,
            &[surface_id],
        ))
        .unwrap();
    manifest
        .upsert(manifest_record(
            &tgt,
            mi_id,
            "assets/materials/surface_inst.acaciadata",
            MATERIAL_INSTANCE_TYPE_NAME,
            &[ms_id],
        ))
        .unwrap();
    manifest
        .upsert(manifest_record(
            &tgt,
            unrelated_shader_id,
            "assets/shaders/other.wgsl",
            SHADER_TYPE_NAME,
            &[],
        ))
        .unwrap();

    // Case 1: broken common.wgsl breaks surface.wgsl, MaterialShader, and MaterialInstance.
    let first_input = hash_bytes(b"common-broken-1");
    manifest
        .set_compiled_outputs(
            vec![
                CompiledOutput {
                    asset_id: common_id,
                    type_name: SHADER_TYPE_NAME.to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/shaders/common.wgsl".to_owned(),
                        message:
                            "shader 'assets/shaders/common.wgsl':\n:1:1: syntax error [assets/shaders/common.wgsl:1]"
                                .to_owned(),
                        input_sha256: first_input.clone(),
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: surface_id,
                    type_name: SHADER_TYPE_NAME.to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/shaders/surface.wgsl".to_owned(),
                        message:
                            "shader 'assets/shaders/surface.wgsl':\n:4:1: syntax error [assets/shaders/common.wgsl:1]"
                                .to_owned(),
                        input_sha256: hash_bytes(b"surface-broken-1"),
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: ms_id,
                    type_name: MATERIAL_SHADER_TYPE_NAME.to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/materials/surface.acaciadata".to_owned(),
                        message: "material shader references failed WGSL".to_owned(),
                        input_sha256: hash_bytes(b"ms-broken-1"),
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: mi_id,
                    type_name: MATERIAL_INSTANCE_TYPE_NAME.to_owned(),
                    state: CompiledOutputState::Failed {
                        source_path: "assets/materials/surface_inst.acaciadata".to_owned(),
                        message: "material instance references failed MaterialShader".to_owned(),
                        input_sha256: hash_bytes(b"mi-broken-1"),
                        last_good: None,
                    },
                },
                CompiledOutput {
                    asset_id: unrelated_shader_id,
                    type_name: SHADER_TYPE_NAME.to_owned(),
                    state: CompiledOutputState::Ready {
                        object_sha256: hash_bytes(b"other-ok"),
                        dependencies: Vec::new(),
                        input_sha256: hash_bytes(b"other-in"),
                    },
                },
            ],
            None,
        )
        .unwrap();

    let roots = root_compiled_asset_diagnostics(&manifest);
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].asset_id, common_id);
    assert_eq!(roots[0].source_path, "assets/shaders/common.wgsl");

    // Diff against None emits the root once; diff against itself emits nothing.
    assert_eq!(diff_root_compiled_diagnostics(None, &manifest), roots);
    assert!(diff_root_compiled_diagnostics(Some(&manifest), &manifest).is_empty());

    // Changing the root failure's message re-emits it once.
    let mut updated = manifest.clone();
    updated
        .set_compiled_outputs(
            vec![CompiledOutput {
                asset_id: common_id,
                type_name: SHADER_TYPE_NAME.to_owned(),
                state: CompiledOutputState::Failed {
                    source_path: "assets/shaders/common.wgsl".to_owned(),
                    message:
                        "shader 'assets/shaders/common.wgsl':\n:2:1: different error [assets/shaders/common.wgsl:2]"
                            .to_owned(),
                    input_sha256: hash_bytes(b"common-broken-2"),
                    last_good: None,
                },
            }],
            None,
        )
        .unwrap();
    let changed = diff_root_compiled_diagnostics(Some(&manifest), &updated);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].asset_id, common_id);
    assert!(changed[0].message.contains("different error"));
}

#[cfg(not(feature = "shader-compiler"))]
#[test]
fn build_only_match_check_detects_missing_stale_and_shader_library_state() {
    use acacia_asset::CompiledShaderLibrary;

    use super::{CollectedMaterialEntry, compiled_state_matches_build_only};

    let tgt = target("linux", ImportRole::Client);
    let ms_id = AssetId::new();
    let record = manifest_record(
        &tgt,
        ms_id,
        "assets/materials/unused.acaciadata",
        MATERIAL_SHADER_TYPE_NAME,
        &[],
    );
    let raw_sha = record.outputs[0].object_sha256.clone();
    let entries = vec![CollectedMaterialEntry {
        asset_id: ms_id,
        type_name: MATERIAL_SHADER_TYPE_NAME.to_owned(),
        raw_sha256: raw_sha.clone(),
    }];

    let mut manifest = ImportManifest::new(tgt.clone());
    manifest.upsert(record).unwrap();
    assert!(
        !compiled_state_matches_build_only(&manifest, &entries),
        "empty compiled outputs must report pending BuildOnly update"
    );

    manifest
        .set_compiled_outputs(
            vec![CompiledOutput {
                asset_id: ms_id,
                type_name: MATERIAL_SHADER_TYPE_NAME.to_owned(),
                state: CompiledOutputState::BuildOnly {
                    input_sha256: raw_sha.clone(),
                },
            }],
            None,
        )
        .unwrap();
    assert!(compiled_state_matches_build_only(&manifest, &entries));

    manifest
        .set_compiled_outputs(
            vec![CompiledOutput {
                asset_id: ms_id,
                type_name: MATERIAL_SHADER_TYPE_NAME.to_owned(),
                state: CompiledOutputState::BuildOnly {
                    input_sha256: hash_bytes(b"stale-raw"),
                },
            }],
            None,
        )
        .unwrap();
    assert!(!compiled_state_matches_build_only(&manifest, &entries));

    manifest
        .set_compiled_outputs(
            vec![CompiledOutput {
                asset_id: ms_id,
                type_name: MATERIAL_SHADER_TYPE_NAME.to_owned(),
                state: CompiledOutputState::BuildOnly { input_sha256: raw_sha },
            }],
            Some(CompiledShaderLibrary {
                object_sha256: hash_bytes(b"stale-lib"),
                backends: Vec::new(),
                compilation_stamp: hash_bytes(b"stamp"),
            }),
        )
        .unwrap();
    assert!(!compiled_state_matches_build_only(&manifest, &entries));
}

#[cfg(not(feature = "shader-compiler"))]
#[test]
fn has_rendering_package_detects_enabled_rendering_in_manifest_or_fallback() {
    let rendering_dir = tempfile::tempdir().expect("create rendering manifest dir");
    std::fs::write(
        rendering_dir.path().join("rendering-check.acaprj"),
        "[project]\n\n[engine]\nversion = \"acacia-test-engine\"\n\n\
         [engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .expect("write <name>.acaprj");
    assert_eq!(super::has_rendering_package(rendering_dir.path(), &[]), Ok(true));

    let fallback_dir = tempfile::tempdir().expect("create fallback dir");
    assert_eq!(
        super::has_rendering_package(fallback_dir.path(), &["acacia-rendering".to_owned()]),
        Ok(true)
    );
    assert_eq!(super::has_rendering_package(fallback_dir.path(), &[]), Ok(false));
}
