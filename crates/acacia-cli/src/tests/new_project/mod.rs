use super::*;

#[test]
fn creates_project_structure() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("test-project");

    cmd_new(
        project_name.to_str().unwrap(),
        false,
        "sample-3d-minimal",
        true,
    )
    .unwrap();

    assert!(project_name.join("acacia.toml").exists());
    assert!(project_name.join("assets/worlds/main.acacia").exists());
}

#[test]
fn manifest_is_parseable() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("parse-test");

    cmd_new(
        project_name.to_str().unwrap(),
        false,
        "sample-3d-minimal",
        true,
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
    assert_eq!(
        manifest.build.startup_world.as_deref(),
        Some("assets/worlds/main.acacia")
    );
}

#[test]
fn existing_dir_without_force_fails() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("existing");
    std::fs::create_dir_all(&project_name).unwrap();

    let result = cmd_new(
        project_name.to_str().unwrap(),
        false,
        "sample-3d-minimal",
        true,
    );
    assert!(result.is_err());
}

#[test]
fn force_flag_allows_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("force-test");
    std::fs::create_dir_all(&project_name).unwrap();

    let result = cmd_new(
        project_name.to_str().unwrap(),
        true,
        "sample-3d-minimal",
        true,
    );
    assert!(result.is_ok());
    assert!(project_name.join("acacia.toml").exists());
}

#[test]
fn template_2d_scaffolds_the_2d_flavored_package_set() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("two-d-project");

    cmd_new(
        project_name.to_str().unwrap(),
        false,
        "sample-2d-minimal",
        true,
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
    assert!(
        manifest
            .engine
            .packages
            .enabled
            .iter()
            .any(|id| id == "acacia-rendering2d")
    );
    assert!(
        !manifest
            .engine
            .packages
            .enabled
            .iter()
            .any(|id| id == "acacia-rendering3d")
    );
}

#[test]
fn templates_do_not_infer_host_platform_targets() {
    for template in [
        "sample-core",
        "sample-2d-minimal",
        "sample-3d-minimal",
        "sample-rust-minimal",
        "sample-nostd-minimal",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join(format!("platform-neutral-{template}"));

        cmd_new(project_name.to_str().unwrap(), false, template, true).unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
        assert_eq!(
            manifest.project.name,
            format!("platform-neutral-{template}")
        );
        let enabled = &manifest.engine.packages.enabled;
        assert!(
            !enabled.iter().any(|id| id.starts_with("acacia-platform-")),
            "sample-backed template '{template}' must not append host platform targets: {enabled:?}"
        );
    }
}

#[test]
fn template_rust_minimal_scaffolds_a_buildable_plugin_crate() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("rust-project");

    cmd_new(
        project_name.to_str().unwrap(),
        false,
        "sample-rust-minimal",
        true,
    )
    .unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
    assert_eq!(manifest.engine.packages.enabled, ["acacia-script-rs"]);
    assert!(project_name.join("assets/worlds/main.acacia").exists());

    let crate_manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(project_name.join("assets/scripts/rust/Cargo.toml")).unwrap(),
    )
    .unwrap();
    let dependency_path = crate_manifest["dependencies"]["acacia-script-rs"]["path"]
        .as_str()
        .expect("the scripting dependency must keep a path");
    assert!(
        Path::new(dependency_path).is_absolute(),
        "a scaffolded plugin crate must reach the engine by absolute path: {dependency_path}"
    );
}

#[test]
fn unknown_template_is_rejected_with_a_helpful_message() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("bogus-template-project");

    let result = cmd_new(
        project_name.to_str().unwrap(),
        false,
        "does-not-exist",
        true,
    );

    let err = result.unwrap_err().to_string();
    assert!(err.contains("does-not-exist"));
    assert!(!project_name.exists());
}

#[test]
fn template_id_is_case_sensitive() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("upper-case-template");

    let result = cmd_new(
        project_name.to_str().unwrap(),
        false,
        "SAMPLE-2D-MINIMAL",
        true,
    );

    assert!(result.is_err());
}

#[test]
fn env_var_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let lib_dir = dir.path().join("engine-libs");
    std::fs::create_dir_all(&lib_dir).unwrap();
    std::fs::write(lib_dir.join("Acacia.Engine.dll"), b"fake").unwrap();
    std::fs::write(lib_dir.join("Acacia.SourceGenerator.dll"), b"fake-gen").unwrap();

    // Safety: This test does not run in parallel with other tests that read
    // ACACIA_ENGINE_DIR.
    unsafe {
        std::env::set_var("ACACIA_ENGINE_DIR", lib_dir.to_str().unwrap());
    }
    let result = resolve_engine_paths();
    unsafe {
        std::env::remove_var("ACACIA_ENGINE_DIR");
    }

    assert!(result.is_some());
    let paths = result.unwrap();
    assert!(paths.engine_dll.exists());
    assert!(paths.source_generator_dll.is_some());
}
