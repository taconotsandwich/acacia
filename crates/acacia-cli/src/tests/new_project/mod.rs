use std::path::Path;

use super::*;

/// Run `acacia new` with a launcher store in the project's own folder.
fn new_project(project: &Path, force: bool, template: &str) -> Result<(), CliError> {
    cmd_new(&store(project), project.to_str().unwrap(), force, template, true)
}

fn store(project: &Path) -> LauncherStore {
    LauncherStore::at(project.with_file_name("launcher"))
}

#[test]
fn creates_project_structure() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("test-project");

    new_project(&project_name, false, "sample-3d-minimal").unwrap();

    assert!(project_name.join("test-project.acaprj").exists());
    assert!(project_name.join("assets/worlds/main.acacia").exists());
}

#[test]
fn manifest_is_parseable() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("parse-test");

    new_project(&project_name, false, "sample-3d-minimal").unwrap();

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

    let result = new_project(&project_name, false, "sample-3d-minimal");
    assert!(result.is_err());
}

#[test]
fn force_flag_allows_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("force-test");
    std::fs::create_dir_all(&project_name).unwrap();

    let result = new_project(&project_name, true, "sample-3d-minimal");
    assert!(result.is_ok());
    assert!(project_name.join("force-test.acaprj").exists());
}

#[test]
fn template_2d_scaffolds_the_2d_flavored_package_set() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("two-d-project");

    new_project(&project_name, false, "sample-2d-minimal").unwrap();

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

        new_project(&project_name, false, template).unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
        assert_eq!(manifest.project.name, format!("platform-neutral-{template}"));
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

    new_project(&project_name, false, "sample-rust-minimal").unwrap();

    let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
    assert_eq!(manifest.engine.packages.enabled, ["acacia-script-rs"]);
    assert!(project_name.join("assets/worlds/main.acacia").exists());

    let crate_manifest = toml::from_str::<toml::Value>(
        &std::fs::read_to_string(project_name.join("assets/scripts/rust/Cargo.toml")).unwrap(),
    )
    .unwrap();
    let dependency_path = crate_manifest["dependencies"]["acacia"]["path"]
        .as_str()
        .expect("the `acacia` dependency must keep a path");
    assert!(
        Path::new(dependency_path).is_absolute(),
        "a scaffolded plugin crate must reach the engine by absolute path: {dependency_path}"
    );
}

#[test]
fn unknown_template_is_rejected_with_a_helpful_message() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("bogus-template-project");

    let result = new_project(&project_name, false, "does-not-exist");

    let CliError::Project(err) = result.unwrap_err() else {
        panic!("expected Project error");
    };
    assert!(matches!(
        *err,
        acacia_project::scaffold::ProjectError::UnknownTemplate { ref id } if id == "does-not-exist"
    ));
    assert!(!project_name.exists());
}

#[test]
fn template_id_is_case_sensitive() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("upper-case-template");

    let result = new_project(&project_name, false, "SAMPLE-2D-MINIMAL");

    assert!(result.is_err());
}

#[test]
fn scaffolded_project_has_no_directory_build_props_and_uses_acacia_sdk_for_csharp() {
    let dir = tempfile::tempdir().unwrap();
    let project_name = dir.path().join("sdk-project");

    new_project(&project_name, false, "sample-3d-minimal").unwrap();
    assert!(!project_name.join("Directory.Build.props").exists());

    let csproj_path = acacia_project::scaffold::ensure_csproj(&project_name, "sdk-project").unwrap();
    let csproj = std::fs::read_to_string(&csproj_path).unwrap();
    assert!(csproj.contains(r#"<Project Sdk="Acacia.Sdk">"#));
    let global_json = std::fs::read_to_string(project_name.join("global.json")).unwrap();
    assert!(global_json.contains(r#""Acacia.Sdk""#));
    assert!(!project_name.join("Directory.Build.props").exists());
}

#[test]
fn a_new_project_joins_the_launchers_list_first() {
    let dir = tempfile::tempdir().unwrap();
    let projects = ["first", "second"].map(|name| dir.path().join(name));
    for project in &projects {
        new_project(project, false, "sample-core").unwrap();
    }

    let config = store(&projects[0]).load_config().unwrap().config;
    let paths = |records: &[acacia_launcher::config::ProjectRecord]| -> Vec<_> {
        records.iter().map(|record| record.path.clone()).collect()
    };
    let [first, second] = projects;
    assert_eq!(paths(&config.known_projects), [first.clone(), second.clone()]);
    assert_eq!(paths(&config.recent_projects), [second, first]);
}

#[test]
fn a_refused_project_joins_no_list() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("game");
    std::fs::create_dir(&project).unwrap();

    let error = new_project(&project, false, "sample-core").unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "directory '{}' already exists. Use --force to overwrite.",
            project.display()
        )
    );
    let error = new_project(&dir.path().join("Not A Name"), false, "sample-core").unwrap_err();
    assert!(matches!(error, CliError::Launcher(_)), "{error}");
    let config = store(&project).load_config().unwrap().config;
    assert!(config.known_projects.is_empty() && config.recent_projects.is_empty());
}
