#[test]
fn template_rust_minimal_absolutizes_plugin_dependency_paths() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-rust");

    create_project(
        &project_path,
        "template-rust",
        ScaffoldOptions {
            template_id: "rust-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let crate_manifest_path = project_path.join("game-scripts/Cargo.toml");
    assert!(
        crate_manifest_path.is_file(),
        "the Rust template must scaffold its plugin crate"
    );
    let crate_manifest =
        toml::from_str::<toml::Value>(&std::fs::read_to_string(&crate_manifest_path).unwrap())
            .unwrap();
    let dependency_path = crate_manifest["dependencies"]["acacia-script-rs"]["path"]
        .as_str()
        .expect("the scripting dependency must keep a path");
    let dependency_path = std::path::Path::new(dependency_path);
    assert!(
        dependency_path.is_absolute(),
        "a scaffolded plugin crate cannot reach the engine through the sample's \
         relative path: {}",
        dependency_path.display()
    );
    assert!(
        dependency_path.is_dir(),
        "the rewritten dependency must name a real crate directory: {}",
        dependency_path.display()
    );

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    let plugin = &manifest.native_plugins["game-scripts"];
    assert_eq!(plugin.path, "game-scripts");
    assert!(!plugin.importers);

    assert!(
        !project_path.join("game-scripts/target").exists(),
        "the scaffold must not copy a plugin crate's build directory"
    );

    assert!(
        !project_path.join(".acacia/imports").exists(),
        "the scaffold must not copy the sample's import cache: its manifests \
         name objects that do not exist in the new project"
    );
    assert!(
        project_path.join(".acacia/hooks/pre-commit").is_file(),
        "skipping the import cache must not take the rest of .acacia with it"
    );
}

#[test]
fn template_rust_minimal_plugin_links_into_the_embedded_host() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-rust-crate-type");

    create_project(
        &project_path,
        "template-rust-crate-type",
        ScaffoldOptions {
            template_id: "rust-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let crate_manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(project_path.join("game-scripts/Cargo.toml")).unwrap(),
    )
    .unwrap();
    let crate_types = crate_manifest["lib"]["crate-type"]
        .as_array()
        .expect("the plugin crate must declare its crate types")
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<Vec<_>>();

    assert!(
        crate_types.contains(&"cdylib"),
        "a dev/editor build loads the plugin as a dynamic library: {crate_types:?}"
    );
    assert!(
        crate_types.contains(&"rlib"),
        "a release build reaches the plugin through `extern crate`, which a \
         cdylib alone cannot satisfy: {crate_types:?}"
    );
}

#[test]
fn package_driven_script_rs_scaffold_keeps_the_plugin_crate() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("package-driven-rust");

    create_project_with_packages(
        &project_path,
        "package-driven-rust",
        PackageScaffoldOptions {
            engine_packages: vec!["acacia-script-rs".to_string()],
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    assert_eq!(manifest.engine.packages.enabled, vec!["acacia-script-rs"]);
    assert_eq!(manifest.native_plugins["game-scripts"].path, "game-scripts");
    assert!(project_path.join("game-scripts/src/lib.rs").is_file());
    assert!(!project_path.join("assets/scripts").exists());
}

#[test]
fn rust_scripting_selects_the_rust_sample_over_a_renderer() {
    let script_rs = resolve_engine_packages(["acacia-script-rs"]).unwrap();
    assert_eq!(sample_id_for_packages(&script_rs), "rust-minimal");

    let with_renderer = resolve_engine_packages(["acacia-script-rs", "acacia-render3d"]).unwrap();
    assert_eq!(sample_id_for_packages(&with_renderer), "rust-minimal");
}
