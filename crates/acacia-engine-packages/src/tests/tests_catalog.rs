#[test]
fn terrain_is_its_own_3d_render_package() {
    let resolved = resolve_engine_packages(["acacia-terrain3d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering3d"));
    assert!(resolved.contains("acacia-terrain3d"));
    let features = runtime_cargo_features_for_package("acacia-terrain3d");
    assert_eq!(features, ["acacia-terrain3d"]);
}

#[test]
fn terrain2d_package_requires_rendering2d_and_weakly_enables_physics2d() {
    let terrain = package_spec("acacia-terrain2d").expect("Terrain2D has an engine package");
    assert_eq!(terrain.requires, ["acacia-rendering2d"]);

    let resolved = resolve_engine_packages(["acacia-terrain2d"]).unwrap();
    for required in [
        "acacia-core",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-terrain2d",
    ] {
        assert!(resolved.contains(required), "Terrain2D requires {required}");
    }
    for excluded in ["acacia-physics2d", "acacia-rendering3d", "acacia-terrain3d"] {
        assert!(
            !resolved.contains(excluded),
            "Terrain2D must not require {excluded}"
        );
    }
    assert_eq!(
        runtime_cargo_features_for_package("acacia-terrain2d"),
        ["acacia-terrain2d"]
    );
    let client = generated_cargo_feature_entries_for_package(
        CargoFeatureContext::Runtime,
        "acacia-terrain2d",
    );
    for required in [
        "acacia-rendering2d",
        "dep:acacia-terrain-runtime",
        "acacia-terrain-runtime/terrain2d",
        "acacia-terrain-runtime/render-2d",
    ] {
        assert!(
            client.iter().any(|entry| entry == required),
            "missing client feature {required}"
        );
    }

    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-terrain2d"),
        ["internal-server-terrain2d"]
    );
    let server_closure = resolved
        .enabled()
        .iter()
        .flat_map(|package| server_runtime_cargo_features_for_package(package))
        .copied()
        .collect::<BTreeSet<_>>();
    assert!(server_closure.contains("internal-server-terrain2d"));
    for excluded in [
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-terrain2d",
        "acacia-physics2d",
    ] {
        assert!(
            !server_closure.contains(excluded),
            "server closure must not select {excluded}"
        );
    }

    let physics = resolve_engine_packages(["acacia-physics2d"]).unwrap();
    assert!(!physics.contains("acacia-terrain2d"));
    assert!(!physics.contains("acacia-terrain3d"));
    for (context, alias) in [
        (
            CargoFeatureContext::Runtime,
            "acacia-terrain-runtime",
        ),
        (CargoFeatureContext::EditorManifest, "acacia-terrain"),
        (
            CargoFeatureContext::Facade,
            "acacia-terrain-runtime",
        ),
    ] {
        let expected = format!("{alias}?/physics-2d");
        let catalog_entries = cargo_feature_entries_for_package(context, "acacia-physics2d");
        assert!(
            catalog_entries.iter().any(|entry| *entry == expected),
            "{context:?} catalog must weakly forward Terrain2D physics"
        );
        assert!(
            catalog_entries
                .iter()
                .filter(|entry| entry.contains(alias))
                .all(|entry| entry.starts_with(&format!("{alias}?/"))),
            "{context:?} physics must not eagerly activate the terrain dependency: {catalog_entries:?}"
        );
    }
}

#[test]
fn cloth_is_its_own_3d_package() {
    let resolved = resolve_engine_packages(["acacia-cloth"]).unwrap();
    assert!(resolved.contains("acacia-rendering3d"));
    assert!(resolved.contains("acacia-physics3d"));
    assert!(resolved.contains("acacia-cloth"));
    assert!(runtime_cargo_features_for_package("acacia-cloth").contains(&"acacia-cloth"));
}

#[test]
fn behavior_and_collections_are_explicit_feature_packages() {
    let resolved = resolve_engine_packages(["acacia-behavior", "acacia-collections"]).unwrap();
    assert!(resolved.contains("acacia-behavior"));
    assert!(resolved.contains("acacia-collections"));
    assert!(runtime_cargo_features_for_package("acacia-behavior").contains(&"acacia-behavior"));
    assert!(
        runtime_cargo_features_for_package("acacia-collections").contains(&"acacia-collections")
    );
}

#[test]
fn timeline_includes_audio_track_dependency() {
    let resolved = resolve_engine_packages(["acacia-timeline"]).unwrap();
    assert!(resolved.contains("acacia-animation3d"));
    assert!(resolved.contains("acacia-audio"));
    assert!(resolved.contains("acacia-timeline"));
}

#[test]
fn aseprite_import_is_an_independent_tooling_package() {
    let resolved = resolve_engine_packages(["acacia-import-aseprite"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering2d"));
    assert!(resolved.contains("acacia-import-aseprite"));
    assert!(!resolved.contains("acacia-animation2d"));
    assert!(runtime_cargo_features_for_package("acacia-import-aseprite").is_empty());
    assert!(server_runtime_cargo_features_for_package("acacia-import-aseprite").is_empty());
    let spec = package_spec("acacia-import-aseprite").unwrap();
    assert!(spec.runtime_feature_entries.is_empty());
    assert!(spec.server_runtime_features.is_empty());
    assert_eq!(
        cargo_features_for_package(CargoFeatureContext::Import, "acacia-import-aseprite"),
        ["acacia-import-aseprite"]
    );
}

#[test]
fn platform_build_package_registers_no_target_by_itself() {
    let resolved = resolve_engine_packages([PLATFORM_BUILD_PACKAGE]).unwrap();
    assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
    assert!(enabled_platform_build_targets(&resolved).is_empty());
}

#[test]
fn platform_targets_are_package_filtered() {
    let resolved =
        resolve_engine_packages(["acacia-platform-macos", "acacia-platform-bare"]).unwrap();
    let targets = enabled_platform_build_targets(&resolved);
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].token, "macos");
    assert_eq!(targets[0].package_id, "acacia-platform-macos");
    assert_eq!(targets[1].token, "bare");
    assert_eq!(targets[1].package_id, "acacia-platform-bare");
    assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
    assert!(!targets.iter().any(|target| target.token == "linux"));
}

#[test]
fn managed_defines_cover_transitive_enabled_packages() {
    let resolved = resolve_engine_packages(["acacia-ui", "acacia-rendering2d"]).unwrap();
    let defines = managed_engine_package_defines(&resolved);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    assert_eq!(
        managed_engine_package_define("acacia-particles2d"),
        "ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
    );
}

#[test]
fn http_package_has_one_managed_surface_and_a_server_only_native_slice() {
    let resolved = resolve_engine_packages(["acacia-http"]).unwrap();
    let defines = managed_engine_package_defines(&resolved);

    assert!(resolved.contains("acacia-core"));
    assert!(resolved.contains("acacia-http"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
    assert_eq!(
        runtime_cargo_features_for_package("acacia-http"),
        &["acacia-http"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-http"),
        &["internal-server-http"]
    );
}

#[test]
fn editor_build_managed_defines_include_explicit_editor_host_package() {
    let resolved = resolve_editor_engine_packages(["acacia-editor", "acacia-ui"]).unwrap();
    let defines = managed_engine_package_defines(&resolved);

    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
}

#[test]
fn editor_profile_tomls_resolve_through_catalog() {
    let root = editor_build_profile_root(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    );
    let profiles = list_editor_build_profiles(&root).unwrap();
    let ids = profiles
        .iter()
        .map(|profile| profile.id.as_str())
        .collect::<Vec<_>>();

    assert_eq!(ids, ["2d", "3d", "core", "editor-core", "full", "headless"]);

    let core = resolve_editor_build_profile(&root, "core").unwrap();
    assert!(core.packages.requested().is_empty());
    assert!(core.packages.contains(REQUIRED_ENGINE_PACKAGE));
    assert!(!core.packages.contains(EDITOR_CORE_PACKAGE));
    assert!(!core.packages.contains("acacia-input"));
    assert!(!core.packages.contains("acacia-rendering"));
    assert!(!core.packages.contains("acacia-window"));
    assert!(!core.packages.contains("acacia-persistence"));
    assert!(!core.packages.contains("acacia-ui"));
    assert!(!core.packages.contains("acacia-rendering2d"));
    assert!(!core.packages.contains("acacia-rendering3d"));

    // `headless` is `full` minus the editor: every optional non-editor
    // package resolves, but never `acacia-editor`, so the bundle carries the
    // CLI + managed engine with no editor/launcher artifacts.
    let headless = resolve_editor_build_profile(&root, "headless").unwrap();
    assert!(headless.packages.contains(REQUIRED_ENGINE_PACKAGE));
    assert!(headless.packages.contains("acacia-rendering"));
    assert!(headless.packages.contains("acacia-window"));
    assert!(!headless.packages.contains(EDITOR_CORE_PACKAGE));

    let editor_core = resolve_editor_build_profile(&root, "editor-core").unwrap();
    assert_eq!(
        editor_core.packages.requested(),
        &[EDITOR_CORE_PACKAGE.to_string()]
    );
    assert!(editor_core.packages.contains(REQUIRED_ENGINE_PACKAGE));
    assert!(editor_core.packages.contains(EDITOR_CORE_PACKAGE));
    // The editor shell is an Acacia UI document, so the editor package brings
    // UI and the window and rendering it draws through, but no content
    // renderer.
    assert!(editor_core.packages.contains("acacia-ui"));
    assert!(editor_core.packages.contains("acacia-window"));
    assert!(editor_core.packages.contains("acacia-rendering"));
    assert!(!editor_core.packages.contains("acacia-rendering2d"));
    assert!(!editor_core.packages.contains("acacia-rendering3d"));
    assert!(package_spec(EDITOR_CORE_PACKAGE)
        .unwrap()
        .crates
        .contains(&"acacia-ui-compiler"));

    let two_d = resolve_editor_build_profile(&root, "2d").unwrap();
    assert!(two_d.packages.contains(EDITOR_CORE_PACKAGE));
    assert!(two_d.packages.contains("acacia-rendering2d"));
    assert!(two_d.packages.contains("acacia-animation2d"));
    assert!(two_d.packages.contains("acacia-rendering"));
    assert!(two_d.packages.contains("acacia-import-aseprite"));
    assert!(!two_d.packages.contains("acacia-timeline"));
    assert!(!two_d.packages.contains("acacia-rendering3d"));
    let three_d_leaks = two_d
        .packages
        .enabled()
        .iter()
        .filter(|package| package.ends_with("3d"))
        .collect::<Vec<_>>();
    assert!(
        three_d_leaks.is_empty(),
        "2D editor profile resolved opposite-dimension packages: {three_d_leaks:?}"
    );

    let three_d = resolve_editor_build_profile(&root, "3d").unwrap();
    assert!(three_d.packages.contains(EDITOR_CORE_PACKAGE));
    assert!(three_d.packages.contains("acacia-rendering3d"));
    assert!(three_d.packages.contains("acacia-import-gltf"));
    assert!(!three_d.packages.contains("acacia-import-fbx"));
    assert!(!three_d.packages.contains("acacia-import-obj"));
    assert!(three_d.packages.contains("acacia-terrain3d"));
    assert!(three_d.packages.contains("acacia-tilemap3d"));
    assert!(!three_d.packages.contains("acacia-rendering2d"));
    let two_d_leaks = three_d
        .packages
        .enabled()
        .iter()
        .filter(|package| package.ends_with("2d"))
        .collect::<Vec<_>>();
    assert!(
        two_d_leaks.is_empty(),
        "3D editor profile resolved opposite-dimension packages: {two_d_leaks:?}"
    );
}

#[test]
fn editor_profile_artifacts_follow_resolved_packages() {
    let root = editor_build_profile_root(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    );

    let core = resolve_editor_build_profile(&root, "core").unwrap();
    let core_artifacts = bundle_artifacts_for_packages(&core.packages);
    assert_eq!(
        core_artifacts,
        vec![BundleArtifact::Cli, BundleArtifact::ManagedEngine]
    );

    // The named `headless` profile enables the full non-editor package set
    // yet still yields only the CLI + managed-engine artifacts: no editor
    // package means no editor/launcher artifacts, deterministically.
    let headless = resolve_editor_build_profile(&root, "headless").unwrap();
    let headless_artifacts = bundle_artifacts_for_packages(&headless.packages);
    assert_eq!(
        headless_artifacts,
        vec![BundleArtifact::Cli, BundleArtifact::ManagedEngine]
    );

    let editor_core = resolve_editor_build_profile(&root, "editor-core").unwrap();
    let editor_core_artifacts = bundle_artifacts_for_packages(&editor_core.packages);
    assert!(editor_core_artifacts.contains(&BundleArtifact::Cli));
    assert!(editor_core_artifacts.contains(&BundleArtifact::ManagedEngine));
    assert!(editor_core_artifacts.contains(&BundleArtifact::ManagedEditor));
    assert!(editor_core_artifacts.contains(&BundleArtifact::EditorApp));
    assert!(editor_core_artifacts.contains(&BundleArtifact::Launcher));

    let two_d = resolve_editor_build_profile(&root, "2d").unwrap();
    let two_d_artifacts = bundle_artifacts_for_packages(&two_d.packages);
    assert!(two_d_artifacts.contains(&BundleArtifact::Cli));
    assert!(two_d_artifacts.contains(&BundleArtifact::ManagedEngine));
    assert!(two_d_artifacts.contains(&BundleArtifact::ManagedEditor));
    assert!(two_d_artifacts.contains(&BundleArtifact::EditorApp));
    assert!(two_d_artifacts.contains(&BundleArtifact::Launcher));
}

#[test]
fn editor_profiles_list_only_requested_optional_roots() {
    let root = editor_build_profile_root(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    );
    for profile in list_editor_build_profiles(&root).unwrap() {
        for package in &profile.packages {
            if package == "*" {
                continue;
            }
            let spec = package_spec(package).unwrap_or_else(|| {
                panic!(
                    "editor profile {} lists unknown package {package}",
                    profile.id
                )
            });
            assert_eq!(
                spec.kind,
                EnginePackageKind::Optional,
                "editor profile {} must not list required package {package}",
                profile.id
            );
        }
    }
}

#[test]
fn full_editor_profile_expands_all_optional_catalog_packages() {
    let root = editor_build_profile_root(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    );
    let full = resolve_editor_build_profile(&root, "full").unwrap();

    for spec in catalog() {
        if spec.kind == EnginePackageKind::Optional && spec.domain != EnginePackageDomain::Editor {
            assert!(
                full.packages.contains(spec.id),
                "full editor profile should include {}",
                spec.id
            );
        }
    }
    assert!(full.packages.contains(EDITOR_CORE_PACKAGE));
    assert!(full
        .packages
        .requested()
        .iter()
        .any(|package| package == EDITOR_CORE_PACKAGE));
    assert_eq!(
        full.packages.requested().len(),
        catalog()
            .iter()
            .filter(|spec| {
                spec.kind == EnginePackageKind::Optional
                    && spec.domain != EnginePackageDomain::Editor
            })
            .count()
            + 1
    );
}

#[test]
fn editor_package_build_manifest_reports_missing_packages() {
    let full = resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = EditorPackageBuildManifest::new("core", &core);

    assert!(!manifest.supports(&full));
    assert_eq!(
        manifest.missing_packages(&full),
        vec![
            "acacia-post".to_string(),
            "acacia-rendering".to_string(),
            "acacia-rendering3d".to_string()
        ]
    );
}

#[test]
fn editor_package_build_manifest_parser_accepts_only_v1() {
    let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = EditorPackageBuildManifest::new("core", &core);
    let text = serde_json::to_string(&manifest).unwrap();
    assert_eq!(
        parse_editor_package_build_manifest_v1(&text).unwrap(),
        manifest
    );

    let mut unsupported = serde_json::to_value(&manifest).unwrap();
    unsupported["schema"] = serde_json::json!(u32::MAX);
    assert!(matches!(
        parse_editor_package_build_manifest_v1(&unsupported.to_string()),
        Err(EditorPackageBuildManifestV1ParseError::UnsupportedSchema { actual: u32::MAX })
    ));

    let mut missing = serde_json::to_value(&manifest).unwrap();
    missing.as_object_mut().unwrap().remove("schema");
    assert!(matches!(
        parse_editor_package_build_manifest_v1(&missing.to_string()),
        Err(EditorPackageBuildManifestV1ParseError::InvalidJson(_))
    ));

    let mut inexact = serde_json::to_value(&manifest).unwrap();
    inexact["unexpected"] = serde_json::json!(true);
    assert!(matches!(
        parse_editor_package_build_manifest_v1(&inexact.to_string()),
        Err(EditorPackageBuildManifestV1ParseError::InvalidJson(_))
    ));
}

#[test]
fn engine_package_crate_root_is_a_facade_over_focused_modules() {
    let lib_prefix = include_str!("../lib.rs")
        .split("#[cfg(test)]")
        .next()
        .expect("lib source prefix");
    let catalog_src = include_str!("../catalog.rs");
    let resolution_src = include_str!("../resolution.rs");

    for module in [
        "mod catalog;",
        "mod editor_build_plan;",
        "mod features;",
        "mod managed;",
        "mod manifest;",
        "mod platform;",
        "mod profiles;",
        "mod resolution;",
    ] {
        assert!(lib_prefix.contains(module), "root must register `{module}`");
    }
    assert!(
        !lib_prefix.contains("struct RawEnginePackageSpec"),
        "catalog parsing must not live in the crate root"
    );
    assert!(
        !lib_prefix.contains("fn enable_package("),
        "package dependency resolution must not live in the crate root"
    );
    assert!(
        catalog_src.contains("struct RawEnginePackageSpec"),
        "catalog module must own raw catalog parsing"
    );
    assert!(
        resolution_src.contains("fn enable_package("),
        "resolution module must own dependency closure resolution"
    );
}

#[test]
fn feature_sync_module_delegates_to_focused_submodules() {
    let feature_sync_src = include_str!("../feature_sync.rs");
    let cargo_manifest_src = include_str!("../feature_sync/cargo_manifest.rs");
    let contracts_src = include_str!("../feature_sync/contracts.rs");
    let profile_contracts_src = include_str!("../feature_sync/contracts/profiles.rs");
    let editor_build_plan_src = include_str!("../editor_build_plan.rs");

    for module in ["mod cargo_manifest;", "mod contracts;"] {
        assert!(
            feature_sync_src.contains(module),
            "feature_sync must register `{module}`"
        );
    }

    assert!(
        !feature_sync_src.contains("fn read_cargo_dependencies"),
        "cargo manifest introspection must not live in feature_sync"
    );
    assert!(
        cargo_manifest_src.contains("fn read_cargo_dependencies"),
        "cargo_manifest module must own Cargo.toml dependency parsing"
    );

    assert!(
        !feature_sync_src.contains("fn managed_define_contract_report"),
        "contract reports must not live in feature_sync"
    );
    assert!(
        contracts_src.contains("mod profiles;"),
        "contracts must register its focused profile contracts"
    );
    assert!(
        profile_contracts_src.contains("fn managed_define_contract_report"),
        "profile contracts must own the managed-define report"
    );

    assert!(
        !feature_sync_src.contains("pub fn resolve_editor_build_plan"),
        "editor build plan resolution must not be defined in feature_sync"
    );
    assert!(
        editor_build_plan_src.contains("pub fn resolve_editor_build_plan"),
        "editor_build_plan module must own build plan resolution"
    );
}
