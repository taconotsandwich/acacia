use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};

use super::*;
use crate::test_support::{packages, profile_packages};

/// A new project in the project root, on `start` and without a repository.
fn new(config: &LauncherConfig, name: &str, start: ProjectStart) -> NewProject {
    NewProject {
        skip_git_init: true,
        ..NewProject::at(config.project_root.join(name), start)
    }
}

/// Create the project `name` in the project root with `packages`.
fn create_with(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    packages: &[String],
) -> Result<ProjectInfo, LauncherError> {
    let new = new(config, name, ProjectStart::Packages(packages.to_vec()));
    create_project(store, config, &new)
}

#[test]
fn set_project_root_expands_and_persists() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let root = temp.path().join("Projects");

    set_project_root(&store, &mut config, &root).unwrap();
    let reloaded = store.load_config().unwrap().config;

    assert_eq!(reloaded.project_root, root);
    assert!(reloaded.project_root.is_dir());
}

#[test]
fn invalid_project_name_is_rejected_before_creating_a_directory() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    config.project_root = temp.path().join("projects");
    for name in ["My Game", "my_game", "my--game", "-game", "game-"] {
        let error = create_with(&store, &mut config, name, &[]).unwrap_err();
        assert!(matches!(error, LauncherError::InvalidProjectName(_)));
        assert!(!config.project_root.exists());
    }
}

#[test]
fn create_project_scaffolds_real_manifest_and_tracks_recent() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

    let info = create_with(&store, &mut config, "card-grid", &profile_packages("2d")).unwrap();

    assert_eq!(info.name, "card-grid");
    assert!(info.path.join("acacia.toml").exists());
    assert!(info.valid);
    assert!(
        info.engine_packages
            .iter()
            .any(|package| package == "acacia-rendering2d")
    );
    assert!(info.last_opened_unix.is_some_and(|ts| ts > 1_700_000_000));
    assert_eq!(config.recent_projects[0].path, info.path);
}

#[test]
fn create_project_rejects_duplicate_slug() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

    create_with(&store, &mut config, "sample", &profile_packages("3d")).unwrap();
    let err = create_with(&store, &mut config, "sample", &profile_packages("3d")).unwrap_err();

    assert!(matches!(err, LauncherError::ProjectAlreadyExists(_)));
}

#[test]
fn template_presets_resolve_to_project_package_sets() {
    assert_eq!(packages_for_template("sample-core").unwrap(), Vec::<String>::new());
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
    assert!(template_presets().unwrap().iter().any(|(id, _name)| *id == default_id));
}

#[test]
fn packages_for_template_rejects_an_unknown_id() {
    let err = packages_for_template("does-not-exist").unwrap_err();
    assert!(matches!(err, LauncherError::ProjectCreate(_)));
}

#[test]
fn a_project_made_from_a_template_has_its_packages_and_a_repository() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();

    let new = NewProject::at(
        config.project_root.join("preset-2d"),
        ProjectStart::Template("sample-2d-minimal".into()),
    );
    let info = create_project(&store, &mut config, &new).unwrap();

    assert!(
        info.engine_packages
            .iter()
            .any(|package| package == "acacia-rendering2d")
    );
    assert!(info.last_opened_unix.is_some_and(|ts| ts > 1_700_000_000));
    assert!(info.path.join(".git").exists());
}

#[test]
fn package_options_for_selection_show_selected_dependencies_and_required_packages() {
    let selected = packages(&["acacia-rendering2d", "acacia-ui"]);
    let packages = package_options_for_selection(&selected).unwrap();
    let core = packages.iter().find(|package| package.id == "acacia-core").unwrap();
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
    let packages = package_options_for_selection_with_editor_manifest(&Vec::new(), Some(&manifest)).unwrap();
    let render2d = packages
        .iter()
        .find(|package| package.id == "acacia-rendering2d")
        .unwrap();
    let core = packages.iter().find(|package| package.id == "acacia-core").unwrap();

    assert!(core.supported);
    assert!(!core.editable);
    assert!(!render2d.supported);
    assert!(!render2d.editable);
}

#[test]
fn create_project_with_selected_packages_writes_requested_manifest_packages() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let selected = packages(&["acacia-rendering2d", "acacia-ui", "acacia-platform-macos"]);
    let info = create_with(&store, &mut config, "package-choice", &selected).unwrap();

    let manifest = ProjectManifest::load(&info.path).unwrap();
    assert_eq!(manifest.engine.packages.enabled, selected);
    assert!(info.engine_packages.iter().any(|package| package == "acacia-rendering"));
    assert!(info.engine_packages.iter().any(|package| package == "acacia-input"));
}

#[test]
fn create_project_rejects_required_package_selection() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let selected = packages(&["acacia-core"]);

    let err = create_with(&store, &mut config, "package-reject", &selected).unwrap_err();

    assert!(matches!(err, LauncherError::ProjectCreate(_)));
}

#[test]
fn scan_merges_project_root_and_external_known_projects() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let root = temp.path().join("projects");
    set_project_root(&store, &mut config, &root).unwrap();

    create_with(&store, &mut config, "root-project", &profile_packages("3d")).unwrap();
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
    let mut config = store.load_config().unwrap().config;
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
    let mut config = store.load_config().unwrap().config;
    let root = temp.path().join("projects");
    set_project_root(&store, &mut config, &root).unwrap();
    acacia_project::scaffold::create_project_with_packages(
        &root.join("render-project"),
        "render-project",
        PackageScaffoldOptions {
            force: false,
            engine_packages: packages(&["acacia-rendering3d"]),
            skip_git_init: true,
        },
    )
    .unwrap();
    let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
    let manifest = EditorPackageBuildManifest::new("core", &core);
    fs::create_dir_all(root.join("empty_subdir")).unwrap();

    let projects = scan_projects_with_editor_manifest(&config, Some(&manifest));

    assert_eq!(projects.len(), 1);
    assert!(!projects[0].valid);
    let status = &projects[0].status;
    let joined = status
        .strip_prefix("Unsupported by editor build core: missing ")
        .unwrap_or_else(|| panic!("status was {status}"));
    let actual_missing = joined.split(", ").collect::<BTreeSet<_>>();
    let expected_missing = BTreeSet::from(["acacia-post", "acacia-rendering", "acacia-rendering3d"]);
    assert_eq!(actual_missing, expected_missing, "status was {status}");
}

#[test]
fn excluded_in_root_project_stays_hidden_across_rescans_and_restarts_until_import() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let hidden = create_with(&store, &mut config, "hidden-game", &profile_packages("2d"))
        .unwrap()
        .path;
    let visible = create_with(&store, &mut config, "visible-game", &profile_packages("2d"))
        .unwrap()
        .path;

    crate::sessions::unregister_project(&store, &mut config, &hidden).unwrap();

    assert!(hidden.is_dir(), "removing from list keeps the folder on disk");
    assert_eq!(config.excluded_projects, vec![hidden.clone()]);
    let scanned: Vec<_> = scan_projects(&config).into_iter().map(|project| project.path).collect();
    assert_eq!(scanned, vec![visible.clone()]);

    // Reloading state simulates restarting the launcher.
    let mut restarted = store.load_config().unwrap().config;
    assert_eq!(restarted.excluded_projects, vec![hidden.clone()]);
    let rescanned: Vec<_> = scan_projects(&restarted)
        .into_iter()
        .map(|project| project.path)
        .collect();
    assert_eq!(rescanned, vec![visible.clone()]);

    // Importing the excluded folder clears the exclusion and restores it across restarts.
    register_project(&store, &mut restarted, &hidden).unwrap();
    assert!(restarted.excluded_projects.is_empty());
    let after_import: BTreeSet<_> = scan_projects(&restarted)
        .into_iter()
        .map(|project| project.path)
        .collect();
    assert_eq!(after_import, BTreeSet::from([hidden.clone(), visible.clone()]));

    let reloaded = store.load_config().unwrap().config;
    assert!(reloaded.excluded_projects.is_empty());
    let after_restart: BTreeSet<_> = scan_projects(&reloaded)
        .into_iter()
        .map(|project| project.path)
        .collect();
    assert_eq!(after_restart, BTreeSet::from([hidden, visible]));
}

#[test]
fn creating_a_project_at_a_previously_excluded_path_clears_its_exclusion() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let root = temp.path().join("projects");
    set_project_root(&store, &mut config, &root).unwrap();

    let by_packages = root.join("recreated-packages");
    let by_template = root.join("recreated-template");
    config.excluded_projects = vec![by_packages.clone(), by_template.clone()];
    store.save_config(&config).unwrap();

    create_with(&store, &mut config, "recreated-packages", &[]).unwrap();
    assert_eq!(config.excluded_projects, vec![by_template.clone()]);

    let new = new(
        &config,
        "recreated-template",
        ProjectStart::Template("sample-core".into()),
    );
    create_project(&store, &mut config, &new).unwrap();
    assert!(config.excluded_projects.is_empty());
}

/// `create_project` with `force` replaces a folder, so it checks what holds
/// the folder and what it would write first.
#[test]
fn only_force_replaces_a_folder_and_never_one_an_editor_has_open() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let path = create_with(&store, &mut config, "game", &[]).unwrap().path;
    let kept = path.join("kept.txt");
    fs::write(&kept, "work").unwrap();
    let plain = new(&config, "game", ProjectStart::Template("sample-core".into()));
    let forced = NewProject {
        force: true,
        ..plain.clone()
    };

    let error = create_project(&store, &mut config, &plain).unwrap_err();
    assert!(
        matches!(&error, LauncherError::ProjectAlreadyExists(named) if *named == path.display().to_string()),
        "{error}"
    );
    let misnamed = NewProject {
        name: "Not A Name".into(),
        ..forced.clone()
    };
    assert!(matches!(
        create_project(&store, &mut config, &misnamed),
        Err(LauncherError::InvalidProjectName(_))
    ));
    let editor = EditorLock::acquire(&path, HostMode::Live).unwrap();
    assert!(matches!(
        create_project(&store, &mut config, &forced),
        Err(LauncherError::ProjectInUse { .. })
    ));
    assert!(kept.exists());

    drop(editor);
    let replaced = create_project(&store, &mut config, &forced).unwrap();
    assert!(!kept.exists());
    assert_eq!(replaced.path, path);
    assert_eq!(config.known_projects.len(), 1);
}

#[test]
fn a_project_that_cannot_be_scaffolded_is_not_listed() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let new = new(&config, "game", ProjectStart::Template("does-not-exist".into()));

    let error = create_project(&store, &mut config, &new).unwrap_err();

    let LauncherError::ProjectCreate(source) = error else {
        panic!("{error}");
    };
    assert!(matches!(*source, ProjectError::UnknownTemplate { .. }), "{source}");
    assert!(!new.dir.exists());
    assert!(store.load_config().unwrap().config.known_projects.is_empty());
}

#[test]
fn a_project_outside_the_root_is_listed_where_it_was_made() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let outside = temp.path().join("work/outside");
    let new = NewProject {
        skip_git_init: true,
        ..NewProject::at(&outside, ProjectStart::Template("sample-core".into()))
    };

    let made = create_project(&store, &mut config, &new).unwrap();

    assert_eq!((made.path, made.external), (outside.clone(), true));
    let saved = store.load_config().unwrap().config;
    let listed: Vec<_> = scan_projects(&saved).into_iter().map(|project| project.path).collect();
    assert_eq!(listed, [outside]);
}

#[test]
fn a_new_project_is_named_by_its_folder() {
    let named = |dir: &str| NewProject::at(dir, ProjectStart::Packages(Vec::new())).name;
    assert_eq!(named("/work/card-grid"), "card-grid");
    assert_eq!(named("card-grid"), "card-grid");
    // What names no folder of its own is no project name either.
    assert_eq!(named(".."), "..");
}

/// A folder reached another way is the project already listed, not a second
/// one.
#[cfg(unix)]
#[test]
fn a_folder_has_one_spelling_in_the_list() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    let link = temp.path().join("link");
    fs::create_dir_all(real.join("projects/scanned")).unwrap();
    fs::create_dir_all(real.join("outside")).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let record = |path: PathBuf| ProjectRecord {
        path,
        last_opened_unix: None,
    };
    let config = LauncherConfig {
        project_root: link.join("projects"),
        known_projects: vec![record(link.join("outside")), record(real.join("twice"))],
        recent_projects: vec![record(link.join("twice"))],
        excluded_projects: vec![link.join("hidden")],
        ..LauncherConfig::default()
    };
    let spelled = |path: PathBuf| listed_path(&config, path);

    assert_eq!(spelled(real.join("outside")), link.join("outside"));
    assert_eq!(spelled(real.join("hidden")), link.join("hidden"));
    assert_eq!(spelled(link.join("twice")), link.join("twice"));
    assert_eq!(spelled(real.join("twice")), real.join("twice"));
    assert_eq!(spelled(real.join("projects/scanned")), link.join("projects/scanned"));
    assert_eq!(spelled(real.join("projects/not-yet")), link.join("projects/not-yet"));
    assert_eq!(spelled(real.join("projects")), real.join("projects"));
    assert_eq!(spelled(link.join("elsewhere")), link.join("elsewhere"));
    let real = real.canonicalize().unwrap();
    assert_eq!(spelled(link.join("outside/../elsewhere")), real.join("elsewhere"));
}

#[test]
fn a_project_is_named_by_its_folder_or_its_manifest() {
    let folder = std::path::absolute("some/game").unwrap();
    assert_eq!(project_folder(Path::new("some/game")).unwrap(), folder);
    assert_eq!(project_folder(Path::new("some/game/acacia.toml")).unwrap(), folder);
    for invalid in ["", "acacia.toml"] {
        assert!(
            matches!(
                project_folder(Path::new(invalid)),
                Err(LauncherError::InvalidProjectPath(_))
            ),
            "{invalid:?}"
        );
    }
}

#[test]
fn registering_a_listed_project_keeps_when_it_was_opened() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.path().join("projects")).unwrap();
    let made = create_with(&store, &mut config, "game", &[]).unwrap();

    let registered = register_project(&store, &mut config, made.path.join("acacia.toml")).unwrap();

    assert_eq!(registered, made);
    assert_eq!(config.known_projects.len(), 1);
}

/// A launcher in `temp` with the projects `names` in its project root, the
/// last of them opened last.
fn launcher_with(temp: &Path, names: &[&str]) -> (LauncherStore, LauncherConfig) {
    let store = LauncherStore::at(temp.join("state"));
    let mut config = store.load_config().unwrap().config;
    set_project_root(&store, &mut config, temp.join("projects")).unwrap();
    for name in names {
        create_with(&store, &mut config, name, &[]).unwrap();
    }
    (store, config)
}

fn recent_names(store: &LauncherStore) -> Vec<String> {
    recent_projects(store).into_iter().map(|project| project.name).collect()
}

#[test]
fn an_opened_project_joins_the_list_as_the_last_opened() {
    let temp = tempfile::tempdir().unwrap();
    let (store, mut config) = launcher_with(temp.path(), &["first", "second"]);
    let outside = temp.path().join("outside");
    fs::rename(config.project_root.join("first"), &outside).unwrap();

    let opened = record_opened_project(&store, &mut config, outside.join("acacia.toml")).unwrap();

    assert_eq!(opened.path, outside);
    assert!(opened.valid && opened.last_opened_unix.is_some(), "{opened:?}");
    let saved = store.load_config().unwrap().config;
    assert_eq!(saved, config);
    assert_eq!(saved.recent_projects[0].path, outside);
    assert!(scan_projects(&saved).contains(&opened));

    let again = config.project_root.join("second");
    record_opened_project(&store, &mut config, &again).unwrap();
    let recent: Vec<_> = recent_projects(&store)
        .into_iter()
        .map(|project| project.path)
        .collect();
    assert_eq!(recent, [again, outside, config.project_root.join("first")]);
}

#[test]
fn a_folder_that_does_not_open_is_not_recorded() {
    let temp = tempfile::tempdir().unwrap();
    let (store, mut config) = launcher_with(temp.path(), &["game"]);
    let empty = temp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let before = config.clone();

    assert!(matches!(
        record_opened_project(&store, &mut config, temp.path().join("gone")),
        Err(LauncherError::ProjectNotFound(_))
    ));
    assert!(matches!(
        record_opened_project(&store, &mut config, &empty),
        Err(LauncherError::Manifest(_))
    ));
    assert_eq!(store.load_config().unwrap().config, before);
}

#[test]
fn a_recent_project_is_named_by_its_manifest_or_else_its_folder() {
    let temp = tempfile::tempdir().unwrap();
    let (store, config) = launcher_with(temp.path(), &["gone", "renamed"]);
    fs::remove_dir_all(config.project_root.join("gone")).unwrap();
    let manifest = config.project_root.join("renamed/acacia.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace("name = \"renamed\"", "name = \"card-grid\"")).unwrap();

    assert_eq!(recent_names(&store), ["card-grid", "gone"]);
}

/// Reading the recent projects leaves the files alone, so watching the state
/// file and reading it on every change does not change it again.
#[test]
fn recent_projects_that_cannot_be_read_are_none_and_stay_as_they_are() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path());
    assert_eq!(recent_projects(&store), []);
    assert!(!store.state_path().exists());

    fs::create_dir_all(store.state_path().parent().unwrap()).unwrap();
    fs::write(store.state_path(), "not a state file").unwrap();
    assert_eq!(recent_projects(&store), []);
    assert_eq!(fs::read_to_string(store.state_path()).unwrap(), "not a state file");
}

#[test]
fn forgotten_recent_projects_stay_on_the_list() {
    let temp = tempfile::tempdir().unwrap();
    let (store, mut config) = launcher_with(temp.path(), &["gone", "broken", "kept"]);
    let listed = config.known_projects.clone();
    fs::remove_dir_all(config.project_root.join("gone")).unwrap();
    fs::write(config.project_root.join("broken/acacia.toml"), "[project").unwrap();

    prune_recent_projects(&store, &mut config).unwrap();
    assert_eq!(recent_names(&store), ["kept"]);
    assert_eq!(store.load_config().unwrap().config, config);
    assert_eq!(config.known_projects, listed);

    clear_recent_projects(&store, &mut config).unwrap();
    assert_eq!(recent_projects(&store), []);
    assert_eq!(store.load_config().unwrap().config.known_projects, listed);
}
