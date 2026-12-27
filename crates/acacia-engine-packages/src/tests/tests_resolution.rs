#[test]
fn project_resolution_includes_core_and_transitive_dependencies() {
    let resolved = resolve_engine_packages(["acacia-ui"]).unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-editor"));
    assert!(resolved.contains("acacia-ui"));
    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));
}

#[test]
fn dedicated_server_runtime_features_are_explicit_and_headless() {
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-core"),
        &["acacia-core"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-script-cs"),
        &["scripting"]
    );
    assert!(server_runtime_cargo_features_for_package("acacia-rendering2d").is_empty());
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-tilemap"),
        &["internal-server-tilemap"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-terrain3d"),
        &["internal-server-terrain3d"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-cloth"),
        &["internal-server-cloth"]
    );
    assert!(runtime_cargo_features_for_package("acacia-http").is_empty());
    assert!(server_runtime_cargo_features_for_package("acacia-http").is_empty());
    assert!(runtime_cargo_features_for_package("acacia-http-server").is_empty());
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-http-server"),
        &["acacia-http-server"]
    );
    for presentation in [
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-lighting2d",
        "acacia-rendering3d",
        "acacia-ui",
        "acacia-audio",
        "acacia-video",
        "acacia-particles2d",
        "acacia-particles3d",
    ] {
        assert!(
            server_runtime_cargo_features_for_package(presentation).is_empty(),
            "{presentation} leaked into the dedicated server"
        );
    }
}

#[test]
fn navigation_runtime_features_select_only_their_own_dimension() {
    for (package, expected_dimension) in [
        ("acacia-navigation2d", "dimension-2d"),
        ("acacia-navigation3d", "dimension-3d"),
    ] {
        assert!(
            resolve_engine_packages([package])
                .unwrap()
                .contains("acacia-navigation"),
            "{package} must pull in the acacia-navigation base package"
        );
        assert_eq!(runtime_cargo_features_for_package(package), [package]);
        assert_eq!(
            server_runtime_cargo_features_for_package(package),
            [package]
        );

        let dimensions = cargo_feature_entries("acacia-runtime", package)
            .into_iter()
            .filter(|entry| matches!(entry.as_str(), "dimension-2d" | "dimension-3d"))
            .collect::<Vec<_>>();
        assert_eq!(
            dimensions,
            [expected_dimension],
            "{package} must activate only {expected_dimension}"
        );
    }
}

#[test]
fn resolved_csharp_scripting_package_enables_server_scripting() {
    let packages = resolve_engine_packages(["acacia-script-cs"]).unwrap();
    let server_features = packages
        .enabled()
        .iter()
        .flat_map(|package| server_runtime_cargo_features_for_package(package))
        .copied()
        .collect::<BTreeSet<_>>();

    assert!(server_features.contains("scripting"));
}

#[test]
fn editor_build_resolution_does_not_inject_editor_host_package() {
    let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-editor"));
    assert!(resolved.contains("acacia-ui"));
    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(!resolved.contains("acacia-rendering2d"));
}

#[test]
fn rejects_unknown_package_ids() {
    let err = resolve_engine_packages(["does-not-exist"]).unwrap_err();
    assert_eq!(
        err,
        EnginePackageError::Unknown("does-not-exist".to_string())
    );
}

#[test]
fn rejects_duplicate_requested_packages() {
    let err = resolve_engine_packages(["acacia-ui", "acacia-ui"]).unwrap_err();
    assert_eq!(err, EnginePackageError::Duplicate("acacia-ui".to_string()));
}

#[test]
fn rejects_required_package_in_enabled_list() {
    let err = resolve_engine_packages(["acacia-core"]).unwrap_err();
    assert_eq!(
        err,
        EnginePackageError::RequiredListed("acacia-core".to_string())
    );
    assert!(
        resolve_engine_packages(["acacia-editor"])
            .unwrap()
            .contains("acacia-editor")
    );
}

#[test]
fn ui_is_general_and_does_not_require_2d_or_3d_rendering() {
    let spec = package_spec("acacia-ui").unwrap();
    assert_eq!(spec.requires, ["acacia-input", "acacia-window"]);
    assert!(!spec.requires.contains(&"acacia-rendering2d"));
    assert!(!spec.requires.contains(&"acacia-rendering3d"));
}

#[test]
fn window_package_owns_continuous_hosting_without_ui() {
    let resolved = resolve_engine_packages(["acacia-window"]).unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(!resolved.contains("acacia-ui"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));

    let window = package_spec("acacia-window").unwrap();
    assert_eq!(
        window.crates,
        [
            "acacia-window",
            "acacia-window-editor",
            "acacia-window-ffi",
            "acacia-window-script",
            "acacia-winit"
        ]
    );
    assert_eq!(
        runtime_cargo_features_for_package("acacia-window"),
        ["acacia-window"]
    );
    let window_entries = cargo_feature_entries("acacia-runtime", "acacia-window");
    assert!(window_entries.iter().any(|i| i == "internal-window"));
    assert!(window_entries.iter().any(|i| i == "dep:acacia-window-ffi"));
    assert!(!window_entries.iter().any(|i| i == "acacia-ui"));

    let ui_entries = cargo_feature_entries("acacia-runtime", "acacia-ui");
    assert!(ui_entries.iter().any(|i| i == "acacia-window"));
    assert!(!ui_entries.iter().any(|i| i == "internal-window"));

    let render = resolve_engine_packages(["acacia-rendering"]).unwrap();
    assert!(!render.contains("acacia-window"));
    let render_entries = cargo_feature_entries("acacia-runtime", "acacia-rendering");
    assert!(!render_entries.iter().any(|i| i == "internal-window"));
    assert!(!render_entries.iter().any(|i| i == "acacia-window"));
}

#[test]
fn bundled_profiles_do_not_list_required_packages() {
    for profile in list_bundled_editor_build_profiles().unwrap() {
        assert!(
            !profile
                .packages
                .iter()
                .any(|id| id == REQUIRED_ENGINE_PACKAGE)
        );
        resolve_bundled_editor_build_profile(&profile.id).unwrap();
    }
}

#[test]
fn tilemap_is_opt_in_and_depends_on_render2d() {
    let resolved = resolve_engine_packages(["acacia-rendering2d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-tilemap"));
    assert!(!resolved.contains("acacia-lighting2d"));

    let shared_features = runtime_cargo_features_for_package("acacia-rendering");
    assert!(shared_features.contains(&"acacia-rendering"));
    let features = runtime_cargo_features_for_package("acacia-rendering2d");
    assert_eq!(features, ["acacia-rendering2d"]);

    let with_tilemap = resolve_engine_packages(["acacia-tilemap"]).unwrap();
    assert!(with_tilemap.contains("acacia-rendering"));
    assert!(with_tilemap.contains("acacia-rendering2d"));
    assert!(with_tilemap.contains("acacia-tilemap"));
    assert!(!with_tilemap.contains("acacia-animation2d"));
    assert_eq!(
        runtime_cargo_features_for_package("acacia-tilemap"),
        ["acacia-tilemap"]
    );
}

#[test]
fn light2d_package_is_opt_in_and_depends_on_render2d() {
    let resolved = resolve_engine_packages(["acacia-lighting2d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering2d"));
    assert!(resolved.contains("acacia-lighting2d"));
    assert_eq!(
        runtime_cargo_features_for_package("acacia-lighting2d"),
        ["acacia-lighting2d"]
    );
}

#[test]
fn render3d_package_depends_on_shared_rendering() {
    let resolved = resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering3d"));
    assert!(runtime_cargo_features_for_package("acacia-rendering").contains(&"acacia-rendering"));
    assert!(
        runtime_cargo_features_for_package("acacia-rendering3d").contains(&"acacia-rendering3d")
    );

    let render3d = package_spec("acacia-rendering3d").unwrap();
    for tooling_crate in [
        "acacia-gltf",
        "acacia-fbx",
        "acacia-obj",
        "acacia-ufbx",
        "acacia-model-import",
        "acacia-animation3d",
    ] {
        assert!(!render3d.crates.contains(&tooling_crate));
    }
}

#[test]
fn spine_importer_is_an_independent_2d_tooling_package() {
    let spec = package_spec("acacia-import-spine").unwrap();
    assert_eq!(spec.domain, EnginePackageDomain::Tooling);
    assert_eq!(spec.requires, ["acacia-animation2d"]);
    assert_eq!(spec.crates, ["acacia-import-spine"]);
    assert!(spec.runtime_features.is_empty());
    assert!(spec.server_runtime_features.is_empty());
    assert_eq!(spec.import_features, ["acacia-import-spine"]);

    let resolved = resolve_engine_packages(["acacia-import-spine"]).unwrap();
    assert!(resolved.contains("acacia-animation2d"));
    assert!(resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));
}

#[test]
fn model_format_importers_are_independent_tooling_packages() {
    for (package, owned_crate) in [
        ("acacia-import-gltf", "acacia-gltf"),
        ("acacia-import-fbx", "acacia-fbx"),
        ("acacia-import-obj", "acacia-obj"),
    ] {
        let spec = package_spec(package).unwrap();
        assert_eq!(spec.domain, EnginePackageDomain::Tooling);
        assert_eq!(spec.requires, ["acacia-rendering3d"]);
        assert_eq!(spec.crates, [owned_crate]);
        assert!(spec.runtime_features.is_empty());
        assert_eq!(spec.import_features, [package]);
        assert!(!spec.requires.contains(&"acacia-animation3d"));
    }
}

#[test]
fn editor_cargo_features_follow_resolved_package_set() {
    let resolved = resolve_editor_engine_packages(["acacia-ui", "acacia-rendering2d"]).unwrap();
    let features = editor_cargo_features_for_packages(&resolved);

    for expected in [
        "editor-package-acacia-input",
        "editor-package-acacia-rendering",
        "editor-package-acacia-rendering2d",
        "editor-package-acacia-window",
        "editor-package-acacia-ui",
    ] {
        assert!(features.iter().any(|name| name == expected), "{expected}");
    }
    assert!(
        !features
            .iter()
            .any(|i| i == "editor-package-acacia-rendering3d")
    );
    assert!(!features.iter().any(|i| i == "editor-package-acacia-audio"));
}

#[test]
fn ui_package_stays_render_dimension_neutral_for_editor_builds() {
    let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
    let features = editor_cargo_features_for_packages(&resolved);

    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(resolved.contains("acacia-ui"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));
    assert!(features.iter().any(|i| i == "editor-package-acacia-input"));
    assert!(
        features
            .iter()
            .any(|i| i == "editor-package-acacia-rendering")
    );
    assert!(features.iter().any(|i| i == "editor-package-acacia-window"));
    assert!(features.iter().any(|i| i == "editor-package-acacia-ui"));
    assert!(
        !features
            .iter()
            .any(|i| i == "editor-package-acacia-rendering2d")
    );
    assert!(
        !features
            .iter()
            .any(|i| i == "editor-package-acacia-rendering3d")
    );
}
