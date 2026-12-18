#[test]
fn template_rust_minimal_absolutizes_plugin_dependency_paths() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-rust");

    create_project(
        &project_path,
        "template-rust",
        ScaffoldOptions {
            template_id: "sample-rust-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let crate_manifest_path = project_path.join("assets/scripts/rust/Cargo.toml");
    assert!(
        crate_manifest_path.is_file(),
        "the Rust template must scaffold its plugin crate"
    );
    let crate_manifest =
        toml::from_str::<toml::Value>(&std::fs::read_to_string(&crate_manifest_path).unwrap())
            .unwrap();
    let dependency_path = crate_manifest["dependencies"]["acacia"]["path"]
        .as_str()
        .expect("the `acacia` dependency must keep a path");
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
    assert_eq!(plugin.crate_path(), Some("assets/scripts/rust"));
    assert!(!plugin.importers);

    assert!(
        !project_path.join("assets/scripts/rust/target").exists(),
        "the scaffold must not copy a plugin crate's build directory"
    );
    assert!(!project_path.join("global.json").exists());

    assert!(
        project_path.join("imports/assets.registry").is_file(),
        "a scaffolded project must inherit the sample's import store"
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
            template_id: "sample-rust-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let crate_manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(project_path.join("assets/scripts/rust/Cargo.toml")).unwrap(),
    )
    .unwrap();
    let crate_types = crate_manifest["lib"]["crate-type"]
        .as_array()
        .expect("the plugin crate must declare its crate types")
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<Vec<_>>();

    assert_eq!(crate_types, ["rlib"]);
}

#[test]
fn template_nostd_minimal_scaffolds_a_no_std_plugin_crate() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("template-nostd");

    create_project(
        &project_path,
        "template-nostd",
        ScaffoldOptions {
            template_id: "sample-nostd-minimal".to_string(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
    assert_eq!(manifest.build.host.default.as_deref(), Some("handheld"));
    let host = &manifest.build.host.profiles["handheld"];
    assert_eq!(host.kind, crate::manifest::BuildHostKind::NoStd);
    assert_eq!(host.target.as_deref(), Some("aarch64-unknown-none"));
    assert_eq!(host.heap_bytes, Some(8 * 1024 * 1024));

    let crate_manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(project_path.join("assets/scripts/rust/Cargo.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        manifest_string_array(&crate_manifest["features"]["default"]),
        ["std"]
    );
    assert_eq!(
        manifest_string_array(&crate_manifest["features"]["std"]),
        ["acacia/std"]
    );
    assert_eq!(
        crate_manifest["dependencies"]["acacia"]["default-features"].as_bool(),
        Some(false)
    );
    assert_eq!(
        manifest_string_array(&crate_manifest["dependencies"]["acacia"]["features"]),
        ["script"],
        "the no-std plugin names the script API and turns on `acacia/std` only through its own `std` feature"
    );

    let source = std::fs::read_to_string(project_path.join("assets/scripts/rust/src/lib.rs")).unwrap();
    assert!(source.contains("#![cfg_attr(not(feature = \"std\"), no_std)]"));
    assert!(source.contains("request_with_code(0)"));
    assert!(!source.contains("println!"));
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
    assert_eq!(
        manifest.native_plugins["game-scripts"].crate_path(),
        Some("assets/scripts/rust")
    );
    assert!(project_path.join("assets/scripts/rust/src/lib.rs").is_file());
    assert!(collect_csprojs(&project_path.join("assets/scripts/csharp")).is_empty());
    assert!(!project_path.join("global.json").exists());
}

#[test]
fn rust_scripting_selects_the_rust_sample_over_a_renderer() {
    let script_rs = resolve_engine_packages(["acacia-script-rs"]).unwrap();
    assert_eq!(sample_id_for_packages(&script_rs), "sample-rust-minimal");

    let with_renderer =
        resolve_engine_packages(["acacia-script-rs", "acacia-rendering3d"]).unwrap();
    assert_eq!(sample_id_for_packages(&with_renderer), "sample-rust-minimal");
}

fn scaffold_script_dependency(project_path: &Path) -> toml::Value {
    let crate_manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(project_path.join("assets/scripts/rust/Cargo.toml")).unwrap(),
    )
    .unwrap();
    crate_manifest["dependencies"]["acacia"].clone()
}

fn manifest_string_array(value: &toml::Value) -> Vec<&str> {
    value
        .as_array()
        .expect("manifest value must be an array")
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .expect("manifest array entry must be a string")
        })
        .collect()
}

fn scaffold_script_features(project_path: &Path) -> Vec<String> {
    scaffold_script_dependency(project_path)
        .get("features")
        .expect("the `acacia` dependency must carry its features")
        .as_array()
        .expect("the features must be an array")
        .iter()
        .map(|feature| {
            feature
                .as_str()
                .expect("a feature must be a string")
                .to_string()
        })
        .collect()
}

#[test]
fn dimensionless_packages_leave_the_plugin_dependency_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("script-rs-only");

    create_package_project(&project_path, "script-rs-only", &["acacia-script-rs"]);

    let dependency = scaffold_script_dependency(&project_path);
    assert_eq!(
        scaffold_script_features(&project_path),
        ["std", "script"],
        "a project with no dimension enabled must leave the sample's features \
         on the plugin dependency: {dependency:?}"
    );
    assert!(dependency.get("path").is_some());
}

#[test]
fn rendering3d_gives_the_plugin_crate_the_3d_dimension() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("script-rs-3d");

    create_package_project(
        &project_path,
        "script-rs-3d",
        &["acacia-script-rs", "acacia-rendering3d"],
    );

    assert_eq!(
        scaffold_script_features(&project_path),
        ["std", "script", "dimension-3d"]
    );
}

#[test]
fn both_renderers_give_the_plugin_crate_both_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("script-rs-2d-3d");

    create_package_project(
        &project_path,
        "script-rs-2d-3d",
        &[
            "acacia-script-rs",
            "acacia-rendering2d",
            "acacia-rendering3d",
        ],
    );

    assert_eq!(
        scaffold_script_features(&project_path),
        ["std", "script", "dimension-2d", "dimension-3d"],
        "the written dimensions must not depend on which package contributed them"
    );
}

#[test]
fn a_non_renderer_package_still_implies_its_dimension() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("script-rs-physics3d");

    create_package_project(
        &project_path,
        "script-rs-physics3d",
        &["acacia-script-rs", "acacia-physics3d"],
    );

    assert_eq!(
        scaffold_script_features(&project_path),
        ["std", "script", "dimension-3d"],
        "the dimensions come from the package catalog, not from a renderer \
         special case"
    );
}

#[test]
fn reapplying_the_dimensions_replaces_the_array_instead_of_growing_it() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("script-rs-rescaffold");
    let packages = [
        "acacia-script-rs",
        "acacia-rendering2d",
        "acacia-rendering3d",
    ];

    create_package_project(&project_path, "script-rs-rescaffold", &packages);
    create_project_with_packages(
        &project_path,
        "script-rs-rescaffold",
        PackageScaffoldOptions {
            force: true,
            engine_packages: packages.iter().map(|id| (*id).to_string()).collect(),
            skip_git_init: true,
        },
    )
    .unwrap();
    // The scaffold clears the directory first, so re-run the step alone over the
    // manifest it already wrote: that is where an appending write would show.
    let resolved = resolve_engine_packages(packages).unwrap();
    rust_project::apply_engine_package_features(&project_path, &resolved).unwrap();

    assert_eq!(
        scaffold_script_features(&project_path),
        ["std", "script", "dimension-2d", "dimension-3d"]
    );
}

#[test]
fn dimension_features_preserve_the_other_features() {
    let dir = tempfile::tempdir().unwrap();
    let crate_dir = dir.path().join("assets/scripts/rust");
    std::fs::create_dir_all(&crate_dir).unwrap();
    std::fs::write(
        crate_dir.join("Cargo.toml"),
        r#"[dependencies]
acacia = { path = "engine", default-features = false, features = ["std", "dimension-2d"] }
"#,
    )
    .unwrap();

    rust_project::apply_crate_features(&crate_dir, &["dimension-3d"]).unwrap();

    let manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(crate_dir.join("Cargo.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        manifest_string_array(&manifest["dependencies"]["acacia"]["features"]),
        ["std", "dimension-3d"]
    );
}
