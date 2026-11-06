use super::*;
use crate::project::project_info;
use std::collections::BTreeSet;

#[test]
fn store_creates_split_settings_and_state_with_default_project_root() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("user"));
    let config = store.load_config().unwrap();

    assert_eq!(config.project_root, default_project_root());
    assert!(store.settings_path().exists());
    assert!(store.state_path().exists());
    assert!(store.logs_dir().is_dir());
    assert!(store.cache_dir().is_dir());
}

#[test]
fn set_project_root_expands_and_persists() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    let root = temp.path().join("Projects");

    set_project_root(&store, &mut config, &root).unwrap();
    let reloaded = store.load_config().unwrap();

    assert_eq!(reloaded.project_root, root);
    assert!(reloaded.project_root.is_dir());
}

#[test]
fn launcher_settings_and_state_use_explicit_snake_case_schema_names() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.project_root = temp.path().join("projects");
    config.known_projects.push(ProjectRecord {
        path: temp.path().join("known"),
        last_opened_unix: Some(7),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running"),
        pid: 42,
    });

    store.save_config(&config).unwrap();
    let settings = fs::read_to_string(store.settings_path()).unwrap();
    let state = fs::read_to_string(store.state_path()).unwrap();

    assert!(settings.contains("project_root"));
    assert!(!settings.contains("known_projects"));
    assert!(state.contains("known_projects"));
    assert!(state.contains("last_opened_unix"));
    assert!(state.contains("active_sessions"));
    assert!(state.contains("project_path"));
    assert!(!state.contains("project_root"));
}

#[test]
fn the_graphics_backend_choice_persists_in_the_settings_and_defaults_to_native() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    assert_eq!(
        store.load_config().unwrap().graphics_backend,
        GraphicsBackend::Native
    );

    // Settings written before the choice existed still load.
    let root = temp.path().join("projects");
    fs::write(
        store.settings_path(),
        format!("project_root = '{}'\n", root.display()),
    )
    .unwrap();
    let mut config = store.load_config().unwrap();
    assert_eq!(config.project_root, root);
    assert_eq!(config.graphics_backend, GraphicsBackend::Native);

    config.graphics_backend = GraphicsBackend::Wgpu;
    store.save_config(&config).unwrap();
    let settings = fs::read_to_string(store.settings_path()).unwrap();
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(settings.contains("graphics_backend = \"wgpu\""));
    assert!(!state.contains("graphics_backend"));
    assert_eq!(
        store.load_config().unwrap().graphics_backend,
        GraphicsBackend::Wgpu
    );
}

#[test]
fn invalid_project_name_is_rejected_before_creating_a_directory() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.project_root = temp.path().join("projects");
    for name in ["My Game", "my_game", "my--game", "-game", "game-"] {
        let error = create_project_with_git(&store, &mut config, name, &[], true).unwrap_err();
        assert!(matches!(error, LauncherError::InvalidProjectName(_)));
        assert!(!config.project_root.exists());
    }
}

#[test]
fn create_project_scaffolds_real_manifest_and_tracks_recent() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

    let info = create_project_with_git(
        &store,
        &mut config,
        "card-grid",
        &profile_packages("2d"),
        true,
    )
    .unwrap();

    assert_eq!(info.name, "card-grid");
    assert!(info.path.join("acacia.toml").exists());
    assert!(info.valid);
    assert!(
        info.engine_packages
            .iter()
            .any(|package| package == "acacia-rendering2d")
    );
    assert_eq!(config.recent_projects[0].path, info.path);
}

#[test]
fn create_project_rejects_duplicate_slug() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

    create_project_with_git(&store, &mut config, "sample", &profile_packages("3d"), true).unwrap();
    let err = create_project_with_git(&store, &mut config, "sample", &profile_packages("3d"), true)
        .unwrap_err();

    assert!(matches!(err, LauncherError::ProjectAlreadyExists(_)));
}

#[test]
fn template_presets_resolve_to_project_package_sets() {
    assert_eq!(
        packages_for_template("sample-core").unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        packages_for_template("sample-2d-minimal").unwrap(),
        ["acacia-rendering2d"]
    );
    assert_eq!(
        packages_for_template("sample-3d-minimal").unwrap(),
        ["acacia-rendering3d"]
    );
    assert_eq!(
        packages_for_template("sample-rust-minimal").unwrap(),
        ["acacia-script-rs"]
    );
    assert_eq!(
        packages_for_template("sample-nostd-minimal").unwrap(),
        ["acacia-script-rs"]
    );
}

#[test]
fn default_template_id_is_one_of_the_template_presets() {
    let default_id = default_template_id().unwrap();
    assert!(
        template_presets()
            .unwrap()
            .iter()
            .any(|(id, _name)| *id == default_id)
    );
}

#[test]
fn packages_for_template_rejects_an_unknown_id() {
    let err = packages_for_template("does-not-exist").unwrap_err();
    assert!(matches!(err, LauncherError::ProjectCreate(_)));
}

#[test]
fn create_project_with_a_template_preset_scaffolds_the_same_packages_as_the_cli() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

    let info = create_project_from_template(&store, &mut config, "preset-2d", "sample-2d-minimal")
        .unwrap();

    assert!(
        info.engine_packages
            .iter()
            .any(|package| package == "acacia-rendering2d")
    );
}

#[test]
fn package_options_for_selection_show_selected_dependencies_and_required_packages() {
    let selected = packages(&["acacia-rendering2d", "acacia-ui"]);
    let packages = package_options_for_selection(&selected).unwrap();
    let core = packages
        .iter()
        .find(|package| package.id == "acacia-core")
        .unwrap();
    let render = packages
        .iter()
        .find(|package| package.id == "acacia-rendering")
        .unwrap();
    let render2d = packages
        .iter()
        .find(|package| package.id == "acacia-rendering2d")
        .unwrap();

    assert!(core.enabled);
    assert!(!core.requested);
    assert!(!core.editable);
    assert!(render.enabled);
    assert!(render.supported);
    assert!(!render.requested);
    assert!(render.editable);
    assert!(render2d.enabled);
    assert!(render2d.supported);
    assert!(render2d.requested);
    assert!(render2d.editable);
}

#[test]
fn package_options_disable_packages_unsupported_by_editor_manifest() {
    let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = EditorPackageBuildManifest::new("core", &core);
    let packages =
        package_options_for_selection_with_editor_manifest(&Vec::new(), Some(&manifest)).unwrap();
    let render2d = packages
        .iter()
        .find(|package| package.id == "acacia-rendering2d")
        .unwrap();
    let core = packages
        .iter()
        .find(|package| package.id == "acacia-core")
        .unwrap();

    assert!(core.supported);
    assert!(!core.editable);
    assert!(!render2d.supported);
    assert!(!render2d.editable);
}

#[test]
fn create_project_with_selected_packages_writes_requested_manifest_packages() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let selected = packages(&["acacia-rendering2d", "acacia-ui", "acacia-platform-macos"]);
    let info =
        create_project_with_git(&store, &mut config, "package-choice", &selected, true).unwrap();

    let manifest = ProjectManifest::load(&info.path).unwrap();
    assert_eq!(manifest.engine.packages.enabled, selected);
    assert!(
        info.engine_packages
            .iter()
            .any(|package| package == "acacia-rendering")
    );
    assert!(
        info.engine_packages
            .iter()
            .any(|package| package == "acacia-input")
    );
}

#[test]
fn create_project_rejects_required_package_selection() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let selected = packages(&["acacia-core"]);

    let err = create_project_with_git(&store, &mut config, "package-reject", &selected, true)
        .unwrap_err();

    assert!(matches!(err, LauncherError::ProjectCreate(_)));
}

#[test]
fn scan_merges_project_root_and_external_known_projects() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    let root = temp.path().join("projects");
    set_project_root(&store, &mut config, &root).unwrap();

    create_project_with_git(
        &store,
        &mut config,
        "root-project",
        &profile_packages("3d"),
        true,
    )
    .unwrap();
    let external = temp.path().join("external");
    acacia_project::scaffold::create_project(
        &external,
        "external",
        acacia_project::scaffold::ScaffoldOptions {
            skip_git_init: true,
            ..acacia_project::scaffold::ScaffoldOptions::default()
        },
    )
    .unwrap();
    register_project(&store, &mut config, &external).unwrap();

    let projects = scan_projects(&config);

    assert_eq!(projects.len(), 2);
    assert!(projects.iter().any(|project| !project.external));
    assert!(projects.iter().any(|project| project.external));
}

#[test]
fn scan_reports_invalid_manifest_without_dropping_project() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    let root = temp.path().join("projects");
    set_project_root(&store, &mut config, &root).unwrap();
    let invalid = root.join("bad");
    fs::create_dir_all(&invalid).unwrap();
    fs::write(invalid.join("acacia.toml"), "[invalid").unwrap();

    let projects = scan_projects(&config);

    assert_eq!(projects.len(), 1);
    assert!(!projects[0].valid);
    assert!(projects[0].status.contains("failed to parse"));
}

#[test]
fn project_info_flags_a_missing_folder_regardless_of_location() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("projects");
    let config = LauncherConfig {
        project_root: root.clone(),
        ..LauncherConfig::default()
    };

    // Inside the project root but deleted from disk: the row must report
    // `missing` so the launcher can still offer "Remove from List" (there
    // is nothing to Trash), otherwise it is stuck in the list forever.
    let internal_missing = project_info(&config, root.join("gone"), None);
    assert!(internal_missing.missing);
    assert!(!internal_missing.external);
    assert!(!internal_missing.valid);

    // Outside the project root and deleted from disk: also removable.
    let external_missing = project_info(&config, temp.path().join("outside-gone"), None);
    assert!(external_missing.missing);
    assert!(external_missing.external);
    assert!(!external_missing.valid);

    // Inside the project root with a real folder: present, not missing.
    let internal_path = root.join("present");
    acacia_project::scaffold::create_project_with_packages(
        &internal_path,
        "present",
        PackageScaffoldOptions {
            force: false,
            engine_packages: packages(&["acacia-rendering2d"]),
            skip_git_init: true,
            engine_paths: None,
        },
    )
    .unwrap();
    let internal_present = project_info(&config, internal_path, None);
    assert!(!internal_present.missing);
    assert!(!internal_present.external);
    assert!(internal_present.valid);

    // Outside the project root with a real folder: present and external.
    let external_path = temp.path().join("outside-present");
    acacia_project::scaffold::create_project_with_packages(
        &external_path,
        "outside-present",
        PackageScaffoldOptions {
            force: false,
            engine_packages: packages(&["acacia-rendering2d"]),
            skip_git_init: true,
            engine_paths: None,
        },
    )
    .unwrap();
    let external_present = project_info(&config, external_path, None);
    assert!(!external_present.missing);
    assert!(external_present.external);
    assert!(external_present.valid);
}

#[test]
fn scan_marks_project_invalid_when_editor_manifest_lacks_packages() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    let root = temp.path().join("projects");
    set_project_root(&store, &mut config, &root).unwrap();
    acacia_project::scaffold::create_project_with_packages(
        &root.join("render-project"),
        "render-project",
        PackageScaffoldOptions {
            force: false,
            engine_packages: packages(&["acacia-rendering3d"]),
            skip_git_init: true,
            engine_paths: None,
        },
    )
    .unwrap();
    let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = EditorPackageBuildManifest::new("core", &core);

    let projects = scan_projects_with_editor_manifest(&config, Some(&manifest));

    assert_eq!(projects.len(), 1);
    assert!(!projects[0].valid);
    let status = &projects[0].status;
    let joined = status
        .strip_prefix("Unsupported by editor build core: missing ")
        .unwrap_or_else(|| panic!("status was {status}"));
    let actual_missing = joined.split(", ").collect::<BTreeSet<_>>();
    let expected_missing =
        BTreeSet::from(["acacia-post", "acacia-rendering", "acacia-rendering3d"]);
    assert_eq!(actual_missing, expected_missing, "status was {status}");
}
