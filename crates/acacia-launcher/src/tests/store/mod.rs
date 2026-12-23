use acacia_core::GraphicsBackendPreference;

use super::*;
use crate::test_support::exited_pid;

#[test]
fn store_creates_split_settings_and_state_with_default_project_root() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("user"));
    let loaded = store.load_config().unwrap();

    assert_eq!(loaded.config.project_root, default_project_root());
    assert!(loaded.set_aside.is_empty());
    assert!(store.settings_path().exists());
    assert!(store.state_path().exists());
    assert!(store.logs_dir().is_dir());
    assert!(store.cache_dir().is_dir());
}

#[test]
fn launcher_settings_and_state_use_explicit_snake_case_schema_names() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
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

/// Another launcher, the one on main among them, shares these files, so the
/// state it writes loads and is written back as it wrote it.
#[test]
fn a_state_file_another_launcher_wrote_loads_and_is_written_back_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    store.ensure_dirs().unwrap();
    let known = temp.path().join("known");
    let running = temp.path().join("running");
    let state = format!(
        "[[known_projects]]\npath = \"{known}\"\nlast_opened_unix = 7\n\n\
         [[recent_projects]]\npath = \"{known}\"\nlast_opened_unix = 7\n\n\
         [[active_sessions]]\nproject_path = \"{running}\"\npid = {pid}\n",
        known = known.display(),
        running = running.display(),
        pid = std::process::id(),
    );
    let settings = format!(
        "project_root = \"{}\"\ngraphics_backend = \"wgpu\"\n",
        temp.path().join("projects").display()
    );
    fs::write(store.state_path(), &state).unwrap();
    fs::write(store.settings_path(), &settings).unwrap();

    let loaded = store.load_config().unwrap();
    store.save_config(&loaded.config).unwrap();

    assert!(loaded.set_aside.is_empty());
    assert_eq!(loaded.config.known_projects[0].path, known);
    assert_eq!(loaded.config.graphics_backend, GraphicsBackendPreference::Wgpu);
    assert_eq!(fs::read_to_string(store.state_path()).unwrap(), state);
    assert_eq!(fs::read_to_string(store.settings_path()).unwrap(), settings);
}

/// A state file a crash cut short.
const TORN: &str = "[[known_projects]]\npath = \"/ke";

#[test]
fn a_file_that_cannot_be_read_is_set_aside_and_its_defaults_are_used() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    store.ensure_dirs().unwrap();
    let root = temp.path().join("projects");
    fs::write(
        store.settings_path(),
        format!("project_root = \"{}\"\n", root.display()),
    )
    .unwrap();
    fs::write(store.state_path(), TORN).unwrap();

    let loaded = store.load_config().unwrap();

    assert_eq!(loaded.config.project_root, root, "the settings still load");
    assert!(loaded.config.known_projects.is_empty());
    let [set_aside] = loaded.set_aside.as_slice() else {
        panic!("only the state is set aside: {:?}", loaded.set_aside);
    };
    assert_eq!(set_aside.file, store.state_path());
    assert!(set_aside.error.contains("line 2"), "{}", set_aside.error);
    let name = set_aside.moved_to.file_name().unwrap().to_str().unwrap();
    let stamp = name
        .strip_prefix("launcher.toml.unreadable-")
        .unwrap_or_else(|| panic!("{name}"));
    assert_eq!(stamp.len(), "yyyymmdd-hhmmss".len(), "{name}");
    assert!(!stamp.starts_with("1970"), "{name}");
    assert_eq!(set_aside.moved_to.parent(), store.state_path().parent());
    assert_eq!(fs::read_to_string(&set_aside.moved_to).unwrap(), TORN);
    // The defaults were saved, so the next launcher reads them.
    assert!(store.load_config().unwrap().set_aside.is_empty());
}

#[test]
fn both_files_can_be_set_aside_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    store.ensure_dirs().unwrap();
    fs::write(store.settings_path(), "project_root = [").unwrap();
    fs::write(store.state_path(), b"\xff\xfe not text").unwrap();

    let loaded = store.load_config().unwrap();

    let files: Vec<_> = loaded.set_aside.iter().map(|set| set.file.clone()).collect();
    assert_eq!(files, [store.settings_path(), store.state_path()]);
    assert!(loaded.set_aside.iter().all(|set| set.moved_to.exists()));
    assert_eq!(loaded.config.project_root, default_project_root());
}

#[test]
fn a_save_leaves_no_file_of_its_own_behind() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let config = store.load_config().unwrap().config;
    store.save_config(&config).unwrap();

    for dir in [store.paths().settings_dir(), store.paths().state_dir()] {
        let left: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().contains(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?} in {}", dir.display());
    }
}

#[test]
fn a_reload_takes_what_another_program_saved() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut mine = store.load_config().unwrap().config;
    let mut theirs = mine.clone();
    theirs.project_root = temp.path().join("projects");
    theirs.excluded_projects = vec![temp.path().join("projects/hidden")];
    store.save_config(&theirs).unwrap();

    store.reload(&mut mine).unwrap();

    assert_eq!(mine, theirs);
}

#[test]
fn a_reload_writes_back_what_was_read_when_a_file_went_bad_or_away() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    config.project_root = temp.path().join("projects");
    config.excluded_projects = vec![temp.path().join("projects/hidden")];
    store.save_config(&config).unwrap();
    let before = config.clone();

    for file in [store.settings_path(), store.state_path()] {
        for contents in [Some(TORN), None] {
            match contents {
                Some(text) => fs::write(&file, text).unwrap(),
                None => fs::remove_file(&file).unwrap(),
            }
            store.reload(&mut config).unwrap();

            assert_eq!(config, before);
            let loaded = store.load_config().unwrap();
            assert!(loaded.set_aside.is_empty());
            assert_eq!(loaded.config, before, "{} {contents:?}", file.display());
        }
    }
}

#[test]
fn the_graphics_backend_choice_persists_in_the_settings_and_defaults_to_native() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    assert_eq!(
        store.load_config().unwrap().config.graphics_backend,
        GraphicsBackendPreference::Native
    );
    assert_eq!(
        crate::config::graphics_backend_label(GraphicsBackendPreference::Native),
        if cfg!(target_os = "macos") { "Metal" } else { "Vulkan" }
    );
    assert_eq!(
        crate::config::graphics_backend_label(GraphicsBackendPreference::Wgpu),
        "wgpu"
    );

    // Settings written before the choice existed still load.
    let root = temp.path().join("projects");
    fs::write(store.settings_path(), format!("project_root = '{}'\n", root.display())).unwrap();
    let mut config = store.load_config().unwrap().config;
    assert_eq!(config.project_root, root);
    assert_eq!(config.graphics_backend, GraphicsBackendPreference::Native);

    config.graphics_backend = GraphicsBackendPreference::Wgpu;
    store.save_config(&config).unwrap();
    let settings = fs::read_to_string(store.settings_path()).unwrap();
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(settings.contains("graphics_backend = \"wgpu\""));
    assert!(!state.contains("graphics_backend"));
    assert_eq!(
        store.load_config().unwrap().config.graphics_backend,
        GraphicsBackendPreference::Wgpu
    );
}

#[test]
fn load_config_prunes_and_persists_sessions_whose_editor_exited() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running-project"),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("stale-project"),
        pid: exited_pid(),
    });
    store.save_config(&config).unwrap();

    let reloaded = store.load_config().unwrap().config;

    assert_eq!(reloaded.active_sessions.len(), 1);
    assert_eq!(reloaded.active_sessions[0].pid, std::process::id());
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("running-project"), "{state}");
    assert!(!state.contains("stale-project"), "{state}");
}

#[test]
fn excluded_projects_persist_and_dedupe_across_reloads() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    let first = temp.path().join("projects/alpha");
    let second = temp.path().join("projects/beta");
    config.excluded_projects = vec![first.clone(), second.clone(), first.clone()];

    store.save_config(&config).unwrap();
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("excluded_projects"), "{state}");

    let reloaded = store.load_config().unwrap().config;
    assert_eq!(reloaded.excluded_projects, vec![first, second]);
}

#[test]
fn startup_files_live_in_the_projects_state_directory() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let project = temp.path().join("project");

    let files = store.startup_files(&project);

    assert_eq!(files.dir(), store.paths().project_state_dir(&project).join("startup"));
    assert_ne!(files.dir(), store.startup_files(&temp.path().join("other")).dir());
}

#[test]
#[ignore = "moves a temporary directory to the operating system Trash"]
fn system_trash_moves_directory_to_os_trash() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("trash-check");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("marker.txt"), "trash").unwrap();

    SystemTrash.move_to_trash(&project).unwrap();

    assert!(!project.exists());
}

#[test]
fn the_package_root_defaults_to_the_packages_folder_and_old_settings_still_load() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    assert_eq!(store.load_config().unwrap().config.package_root, default_package_root());
    assert!(
        !fs::read_to_string(store.settings_path())
            .unwrap()
            .contains("package_root")
    );

    // Settings written before the package root existed still load.
    let root = temp.path().join("projects");
    let settings = format!("project_root = '{}'\n", root.display());
    fs::write(store.settings_path(), &settings).unwrap();
    let loaded = store.load_config().unwrap();
    assert!(loaded.set_aside.is_empty());
    assert_eq!(loaded.config.project_root, root);
    assert_eq!(loaded.config.package_root, default_package_root());
}

#[test]
fn a_package_root_away_from_the_default_persists_in_the_settings() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap().config;
    config.package_root = temp.path().join("packages");
    store.save_config(&config).unwrap();

    let settings = fs::read_to_string(store.settings_path()).unwrap();
    assert!(settings.contains("package_root"), "{settings}");
    assert!(!fs::read_to_string(store.state_path()).unwrap().contains("package_root"));
    assert_eq!(
        store.load_config().unwrap().config.package_root,
        temp.path().join("packages")
    );

    config.package_root = default_package_root();
    store.save_config(&config).unwrap();
    assert!(
        !fs::read_to_string(store.settings_path())
            .unwrap()
            .contains("package_root")
    );
}
