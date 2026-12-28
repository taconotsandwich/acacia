use std::fs;

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::routes::{Route, api, route_spec};
use acacia_project::manifest::ProjectManifest;
use tempfile::TempDir;

use super::*;
use crate::test_support::store_in;

/// A store in a folder of its own, with its project and package roots beside
/// it.
struct Fixture {
    temp: TempDir,
    store: LauncherStore,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let store = store_in(temp.path());
        Self { temp, store }
    }

    fn path(&self, name: &str) -> String {
        self.temp.path().join(name).display().to_string()
    }

    /// Send `arguments`, a JSON object, to the route `api`.
    fn send(&self, api: &str, arguments: serde_json::Value) -> EditorHostResponse {
        acacia_editor_protocol::ensure_editor_registry_with(|_| {});
        let spec = route_spec(api).unwrap();
        let Route::Launcher(route) = spec.route else {
            panic!("{api} is no Launcher route");
        };
        let EditorHostValue::Object(arguments) = EditorHostValue::from_json(arguments) else {
            panic!("arguments are an object");
        };
        let mut request = EditorHostRequest::new(api);
        request.arguments = arguments;
        dispatch(&self.store, route, &request, &AtomicBool::new(false))
    }

    /// The JSON the route answers.
    fn ask(&self, api: &str, arguments: serde_json::Value) -> serde_json::Value {
        let response = self.send(api, arguments);
        assert_eq!(response.error, None, "{api}");
        serde_json::to_value(response.value).unwrap()
    }

    fn refused(&self, api: &str, arguments: serde_json::Value) -> EditorHostError {
        let response = self.send(api, arguments);
        response
            .error
            .unwrap_or_else(|| panic!("{api} answered {:?}", response.value))
    }

    fn create(&self, name: &str) -> serde_json::Value {
        self.ask(
            api::LAUNCHER_PROJECTS_CREATE,
            json!({"options": {"name": name, "templateId": "sample-core", "skipGitInit": true}}),
        )
    }

    /// The names of the listed projects, in order.
    fn listed(&self) -> Vec<String> {
        self.names(json!({}))
    }

    /// The names of the projects `Projects.List` answers `arguments` with.
    fn names(&self, arguments: serde_json::Value) -> Vec<String> {
        let list = self.ask(api::LAUNCHER_PROJECTS_LIST, arguments);
        let projects = list.as_array().unwrap().iter();
        projects
            .map(|project| project["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[test]
fn a_created_project_is_listed_with_what_the_launcher_knows_of_it() {
    let fixture = Fixture::new();
    assert_eq!(fixture.ask(api::LAUNCHER_PROJECTS_LIST, json!({})), json!([]));

    let created = fixture.create("card-grid");

    let path = fixture.temp.path().join("projects/card-grid");
    assert_eq!(created["path"], json!(path.display().to_string()));
    assert_eq!(created["name"], json!("card-grid"));
    assert_eq!(created["status"], json!("Valid"));
    let manifest = ProjectManifest::load(&path).unwrap();
    assert_eq!(created["engineVersion"], json!(manifest.engine.version));
    let config = fixture.store.load_config().unwrap().config;
    let opened = config.recent_projects[0].last_opened_unix.unwrap();
    assert_eq!(created["lastOpened"], json!(iso_8601(opened)));
    assert!(!path.join(".git").exists());
    assert_eq!(fixture.ask(api::LAUNCHER_PROJECTS_LIST, json!({})), json!([created]));
}

#[test]
fn the_list_starts_with_the_project_opened_last() {
    let fixture = Fixture::new();
    for name in ["alpha", "beta", "gamma"] {
        fixture.create(name);
    }
    let mut config = fixture.store.load_config().unwrap().config;
    for (record, opened) in config.known_projects.iter_mut().zip([Some(5), None, Some(9)]) {
        record.last_opened_unix = opened;
    }
    config.recent_projects.clear();
    fixture.store.save_config(&config).unwrap();

    assert_eq!(fixture.listed(), ["gamma", "alpha", "beta"]);
    let list = fixture.ask(api::LAUNCHER_PROJECTS_LIST, json!({}));
    assert_eq!(list[1]["lastOpened"], json!("1970-01-01T00:00:05+00:00"));
    assert_eq!(list[2]["lastOpened"], json!(null));
}

#[test]
fn a_project_is_created_at_a_path_or_by_name_in_a_folder() {
    let fixture = Fixture::new();
    let at_path = fixture.path("work/at-path");
    let made = fixture.ask(
        api::LAUNCHER_PROJECTS_CREATE,
        json!({"path": at_path, "options": {"skipGitInit": true}}),
    );
    assert_eq!((&made["path"], &made["name"]), (&json!(at_path), &json!("at-path")));
    let manifest = ProjectManifest::load(at_path.as_ref()).unwrap();
    let template = crate::project::packages_for_template(&default_template_id().unwrap()).unwrap();
    assert_eq!(manifest.engine.packages.enabled, template);

    let made = fixture.ask(
        api::LAUNCHER_PROJECTS_CREATE,
        json!({"options": {
            "name": "by-name",
            "location": fixture.path("work"),
            "packages": ["acacia-rendering2d"],
        }}),
    );
    assert_eq!(made["path"], json!(fixture.path("work/by-name")));
    let made = fixture.temp.path().join("work/by-name");
    let manifest = ProjectManifest::load(&made).unwrap();
    assert_eq!(manifest.engine.packages.enabled, ["acacia-rendering2d"]);
    assert!(
        made.join(".git").exists(),
        "a project gets a repository unless told not to"
    );
}

#[test]
fn a_new_project_whose_arguments_disagree_is_refused() {
    let fixture = Fixture::new();
    let path = fixture.path("work/game");
    for (arguments, said) in [
        (json!({}), "either 'path'"),
        (json!({"options": {"location": path}}), "either 'path'"),
        (json!({"path": path, "options": {"name": "game"}}), "either 'path'"),
        (json!({"path": path, "options": {"location": path}}), "either 'path'"),
        (
            json!({"path": path, "options": {"templateId": "sample-core", "packages": []}}),
            "either 'templateId' or 'packages'",
        ),
        (
            json!({"path": path, "options": {"template": "sample-core"}}),
            "no 'template'",
        ),
        (json!({"path": 5}), "'path' must be a string"),
        (json!({"path": path, "options": []}), "'options' must be an object"),
        (
            json!({"path": path, "options": {"packages": ["acacia-ui", 5]}}),
            "'packages' must be a list of strings",
        ),
        (
            json!({"path": path, "options": {"packages": "acacia-ui"}}),
            "'packages' must be",
        ),
        (
            json!({"path": path, "options": {"skipGitInit": 1}}),
            "'skipGitInit' must be a bool",
        ),
    ] {
        let error = fixture.refused(api::LAUNCHER_PROJECTS_CREATE, arguments.clone());
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{arguments}");
        assert!(error.message.contains(said), "{arguments}: {}", error.message);
    }
    // A name is one folder below the location, never a way out of it.
    for name in ["../game", "work/game", "Not A Name"] {
        let error = fixture.refused(api::LAUNCHER_PROJECTS_CREATE, json!({"options": {"name": name}}));
        assert_eq!(error.kind, EditorHostErrorKind::Validation, "{name}");
    }
    assert!(!fixture.temp.path().join("work").exists());
    assert!(!fixture.temp.path().join("projects").exists());
    assert!(fixture.listed().is_empty());
}

#[test]
fn a_project_is_created_once() {
    let fixture = Fixture::new();
    let created = fixture.create("game");
    let error = fixture.refused(api::LAUNCHER_PROJECTS_CREATE, json!({"path": created["path"]}));
    assert_eq!(error.kind, EditorHostErrorKind::Project);
    assert!(error.message.contains("already exists"), "{}", error.message);
}

#[test]
fn a_package_is_created_by_name_in_the_package_root_or_at_a_path() {
    let fixture = Fixture::new();
    assert!(route_spec(api::LAUNCHER_PACKAGES_CREATE).unwrap().agent);

    let made = fixture.ask(api::LAUNCHER_PACKAGES_CREATE, json!({"options": {"name": "pixel-fx"}}));
    assert_eq!(
        made,
        json!({"name": "pixel-fx", "path": fixture.path("packages/pixel-fx")})
    );
    let package = fixture.temp.path().join("packages/pixel-fx");
    let manifest = acacia_pkg::manifest::PackageManifest::load(&package).unwrap();
    assert_eq!(manifest.package.name, "pixel-fx");
    assert_eq!(
        fs::read_to_string(package.join("global.json")).unwrap(),
        acacia_project::scaffold::pinned_project_global_json()
    );

    let made = fixture.ask(
        api::LAUNCHER_PACKAGES_CREATE,
        json!({"options": {"name": "by-name", "location": fixture.path("work")}}),
    );
    assert_eq!(made, json!({"name": "by-name", "path": fixture.path("work/by-name")}));
    let at_path = fixture.path("work/at-path");
    let made = fixture.ask(api::LAUNCHER_PACKAGES_CREATE, json!({"path": at_path}));
    assert_eq!(made, json!({"name": "at-path", "path": at_path}));
    assert!(fixture.temp.path().join("work/at-path/package.toml").is_file());
    assert!(fixture.listed().is_empty(), "a package is not a project on the list");
}

#[test]
fn a_new_package_whose_arguments_disagree_is_refused() {
    let fixture = Fixture::new();
    let path = fixture.path("work/kit");
    for (arguments, said) in [
        (json!({}), "either 'path'"),
        (json!({"options": {"location": path}}), "either 'path'"),
        (json!({"path": path, "options": {"name": "kit"}}), "either 'path'"),
        (json!({"path": path, "options": {"location": path}}), "either 'path'"),
        (
            json!({"path": path, "options": {"templateId": "sample-core"}}),
            "no 'templateId'",
        ),
        (json!({"path": 5}), "'path' must be a string"),
        (json!({"path": path, "options": []}), "'options' must be an object"),
        (json!({"options": {"name": 5}}), "'name' must be a string"),
    ] {
        let error = fixture.refused(api::LAUNCHER_PACKAGES_CREATE, arguments.clone());
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{arguments}");
        assert!(error.message.contains(said), "{arguments}: {}", error.message);
    }
    // A name is one folder below the location, never a way out of it.
    for name in ["../escape", "work/kit", "..", ".", ".hidden", "NUL", "Not A Name", ""] {
        let error = fixture.refused(api::LAUNCHER_PACKAGES_CREATE, json!({"options": {"name": name}}));
        assert_eq!(
            error.kind,
            EditorHostErrorKind::Validation,
            "{name:?}: {}",
            error.message
        );
    }
    let error = fixture.refused(api::LAUNCHER_PACKAGES_CREATE, json!({"path": fixture.path("work/..")}));
    assert_eq!(error.kind, EditorHostErrorKind::Validation, "{}", error.message);
    assert!(!fixture.temp.path().join("work").exists());
    assert!(!fixture.temp.path().join("packages").exists());
    assert!(!fixture.temp.path().join("escape").exists());
}

#[test]
fn a_package_is_created_once() {
    let fixture = Fixture::new();
    let made = fixture.ask(api::LAUNCHER_PACKAGES_CREATE, json!({"options": {"name": "kit"}}));
    let manifest = fixture.temp.path().join("packages/kit/package.toml");
    let before = fs::read(&manifest).unwrap();
    let error = fixture.refused(api::LAUNCHER_PACKAGES_CREATE, json!({"path": made["path"]}));
    assert_eq!(error.kind, EditorHostErrorKind::Project);
    assert!(error.message.contains("already exists"), "{}", error.message);
    assert_eq!(fs::read(&manifest).unwrap(), before);
}

#[test]
fn a_removed_project_keeps_its_folder_and_comes_back_when_registered() {
    let fixture = Fixture::new();
    let created = fixture.create("game");
    let path = json!({"path": created["path"]});
    let manifest = fixture.temp.path().join("projects/game/game.acaprj");

    let removed = fixture.send(api::LAUNCHER_PROJECTS_REMOVE, path.clone());
    assert_eq!(removed, EditorHostResponse::success(None));
    assert!(manifest.exists());
    assert!(fixture.listed().is_empty());
    let again = fixture.refused(api::LAUNCHER_PROJECTS_REMOVE, path.clone());
    assert_eq!(again.kind, EditorHostErrorKind::State);
    assert!(again.message.contains("no project is listed"), "{}", again.message);

    let registered = fixture.ask(
        api::LAUNCHER_PROJECTS_REGISTER,
        json!({"path": manifest.display().to_string()}),
    );
    assert_eq!(registered["path"], created["path"]);
    assert_eq!(fixture.listed(), ["game"]);
}

#[test]
fn a_folder_that_holds_no_project_is_not_registered() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.temp.path().join("empty")).unwrap();
    for (path, kind) in [
        (fixture.path("missing"), EditorHostErrorKind::Project),
        (fixture.path("empty"), EditorHostErrorKind::Project),
        (String::new(), EditorHostErrorKind::Validation),
    ] {
        let error = fixture.refused(api::LAUNCHER_PROJECTS_REGISTER, json!({"path": path}));
        assert_eq!(error.kind, kind, "{path:?}: {}", error.message);
    }
    assert!(fixture.listed().is_empty());
}

#[test]
fn a_project_an_editor_has_open_stays_listed() {
    let fixture = Fixture::new();
    let created = fixture.create("game");
    let _editor = EditorLock::acquire(&fixture.temp.path().join("projects/game"), HostMode::Headless).unwrap();
    let error = fixture.refused(api::LAUNCHER_PROJECTS_REMOVE, json!({"path": created["path"]}));
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(fixture.listed(), ["game"]);
}

#[test]
fn a_check_says_what_stops_a_folder_from_opening() {
    let fixture = Fixture::new();
    let root = fixture.temp.path();
    fixture.create("good");
    fs::create_dir(root.join("empty")).unwrap();
    fs::create_dir(root.join("broken")).unwrap();
    fs::write(root.join("broken/broken.acaprj"), "[invalid").unwrap();

    let good = fixture.ask(
        api::LAUNCHER_PROJECTS_CHECK,
        json!({"path": fixture.path("projects/good")}),
    );
    assert_eq!(good["kind"], json!("Valid"));
    assert_eq!(good["name"], json!("good"));
    assert_eq!(good["message"], json!("Ready"));
    assert_ne!(good["engineVersion"], json!(""));
    // A project with no platform package opens, and cannot be built yet.
    assert_eq!(
        good["checks"],
        json!([{
            "title": "No platform target",
            "detail": "Enable a platform package to build the project.",
            "blocksOpen": false,
        }])
    );

    for (folder, kind) in [
        ("missing", "DirectoryMissing"),
        ("empty", "ManifestMissing"),
        ("broken", "ManifestInvalid"),
    ] {
        let checked = fixture.ask(api::LAUNCHER_PROJECTS_CHECK, json!({"path": fixture.path(folder)}));
        assert_eq!(checked["kind"], json!(kind));
        assert_eq!(checked["name"], json!(folder));
        assert_eq!(checked["engineVersion"], json!(""));
        assert_eq!(checked["checks"][0]["blocksOpen"], json!(true), "{folder}");
    }
    assert_eq!(fixture.listed(), ["good"], "a check lists nothing");
}

#[test]
fn settings_change_one_at_a_time_or_together() {
    let fixture = Fixture::new();
    let get = || fixture.ask(api::LAUNCHER_SETTINGS_GET, json!({}));
    let set = |arguments| assert_eq!(fixture.ask(api::LAUNCHER_SETTINGS_SET, arguments), json!(null));
    let (projects, games) = (fixture.path("projects"), fixture.path("games"));
    let (packages, kits) = (fixture.path("packages"), fixture.path("kits"));
    let settings = |project_root: &str, package_root: &str, backend: &str| {
        json!({
            "projectRoot": project_root,
            "packageRoot": package_root,
            "graphicsBackend": backend
        })
    };
    assert_eq!(get(), settings(&projects, &packages, "native"));

    set(json!({"graphicsBackend": "wgpu"}));
    assert_eq!(get(), settings(&projects, &packages, "wgpu"));
    set(json!({"projectRoot": games, "graphicsBackend": null}));
    assert_eq!(get(), settings(&games, &packages, "wgpu"));
    assert!(fixture.temp.path().join("games").is_dir());
    set(json!({"packageRoot": kits}));
    assert_eq!(get(), settings(&games, &kits, "wgpu"));
    assert!(fixture.temp.path().join("kits").is_dir());
    set(json!({"projectRoot": projects, "packageRoot": packages, "graphicsBackend": "native"}));
    assert_eq!(get(), settings(&projects, &packages, "native"));
}

#[test]
fn settings_that_say_nothing_or_nonsense_change_nothing() {
    let fixture = Fixture::new();
    let before = fixture.store.load_config().unwrap().config;
    for (arguments, kind) in [
        (json!({}), EditorHostErrorKind::InvalidArguments),
        (
            json!({"projectRoot": fixture.path("games"), "graphicsBackend": "metal"}),
            EditorHostErrorKind::InvalidArguments,
        ),
        (json!({"projectRoot": 5}), EditorHostErrorKind::InvalidArguments),
        (json!({"projectRoot": ""}), EditorHostErrorKind::Validation),
        (json!({"packageRoot": 5}), EditorHostErrorKind::InvalidArguments),
        (json!({"packageRoot": ""}), EditorHostErrorKind::Validation),
        (
            json!({"packageRoot": fixture.path("kits"), "graphicsBackend": "metal"}),
            EditorHostErrorKind::InvalidArguments,
        ),
    ] {
        let error = fixture.refused(api::LAUNCHER_SETTINGS_SET, arguments.clone());
        assert_eq!(error.kind, kind, "{arguments}: {}", error.message);
    }
    assert_eq!(fixture.store.load_config().unwrap().config, before);
}

#[test]
fn routes_on_a_project_need_its_path() {
    let fixture = Fixture::new();
    for api in [
        api::LAUNCHER_PROJECTS_CHECK,
        api::LAUNCHER_PROJECTS_REGISTER,
        api::LAUNCHER_PROJECTS_REMOVE,
        api::LAUNCHER_PROJECTS_RENAME,
    ] {
        let error = fixture.refused(api, json!({}));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{api}");
        assert!(error.message.contains("'path' is required"), "{api}: {}", error.message);
    }
}

#[test]
fn launcher_rename_route_renames_manifest_preserves_save_name_and_keeps_folder() {
    let fixture = Fixture::new();
    let created = fixture.create("alpha-game");
    let project_dir = fixture.temp.path().join("projects/alpha-game");
    assert!(project_dir.join("alpha-game.acaprj").is_file());

    let renamed = fixture.ask(
        api::LAUNCHER_PROJECTS_RENAME,
        json!({"path": created["path"], "name": "beta-game"}),
    );
    assert_eq!(renamed["oldName"], "alpha-game");
    assert_eq!(renamed["newName"], "beta-game");
    assert_eq!(renamed["saveName"], "alpha-game");
    assert_eq!(renamed["saveNameWritten"], false);
    assert!(project_dir.is_dir());
    assert!(project_dir.join("beta-game.acaprj").is_file());
    assert!(!project_dir.join("alpha-game.acaprj").exists());

    // Refuses while an editor holds the project lock.
    let _lock = EditorLock::acquire(&project_dir, HostMode::Live).unwrap();
    let err = fixture.refused(
        api::LAUNCHER_PROJECTS_RENAME,
        json!({"path": created["path"], "name": "gamma-game"}),
    );
    assert_eq!(err.kind, EditorHostErrorKind::State);
}

/// The arguments of a start, a JSON object.
fn start_arguments(arguments: serde_json::Value) -> BTreeMap<String, EditorHostValue> {
    let EditorHostValue::Object(fields) = EditorHostValue::from_json(arguments) else {
        panic!("arguments are an object");
    };
    fields
}

/// A start is refused before an editor is looked for, so the program that asks
/// ships with none.
fn refused_start(fixture: &Fixture, arguments: serde_json::Value) -> EditorHostError {
    let program = fixture.temp.path().join("no-tools/acacia-launcher");
    match start_editor_beside(&fixture.store, &program, &start_arguments(arguments.clone())) {
        Ok(_) => panic!("{arguments} started an editor"),
        Err(error) => error,
    }
}

#[cfg(unix)]
#[test]
fn a_start_answers_once_its_editor_is_ready_and_a_second_one_is_refused() {
    use crate::test_support::{stand_in_endpoint, stand_in_install, wait_until_gone};

    for headless in [true, false] {
        let fixture = Fixture::new();
        let created = fixture.create("game");
        let project = fixture.temp.path().join("projects/game");
        let program = stand_in_install(fixture.temp.path());
        let arguments = json!({"project": created["path"], "headless": headless});

        let started = |arguments| {
            let stop = AtomicBool::new(false);
            start_to_ready(&fixture.store, &program, &start_arguments(arguments), &stop)
        };

        let answer = started(arguments).unwrap();

        let result = serde_json::to_value(answer).unwrap();
        let pid = result["pid"].as_u64().unwrap();
        let endpoint = headless.then(stand_in_endpoint);
        let mode = if headless { "headless" } else { "live" };
        assert_eq!(
            result,
            json!({
                "project": created["path"],
                "pid": pid,
                "mode": mode,
                "session": endpoint.as_ref().map(|endpoint| &endpoint.session),
                "socket": endpoint.as_ref().map(|endpoint| &endpoint.socket),
            })
        );

        for headless in [true, false] {
            let arguments = json!({"project": created["path"], "headless": headless});
            let error = started(arguments).unwrap_err();
            assert_eq!(error.kind, EditorHostErrorKind::State);
            assert!(
                error.message.contains(&format!("process id {pid}")),
                "{}",
                error.message
            );
        }

        fs::remove_dir_all(&project).unwrap();
        wait_until_gone(pid.try_into().unwrap());
    }
}

#[cfg(unix)]
#[test]
fn stopping_a_start_leaves_its_project_closed() {
    use crate::test_support::stand_in_install;

    for headless in [true, false] {
        let fixture = Fixture::new();
        let created = fixture.create("game");
        let program = stand_in_install(fixture.temp.path());
        let arguments = start_arguments(json!({"project": created["path"], "headless": headless}));

        let error = start_to_ready(&fixture.store, &program, &arguments, &AtomicBool::new(true)).unwrap_err();

        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert_eq!(error.message, LauncherError::StartCancelled.to_string());
        let project = fixture.temp.path().join("projects/game");
        ensure_closed(&fixture.store.load_config().unwrap().config, &project).unwrap();
    }
}

#[test]
fn a_start_whose_arguments_do_not_fit_is_refused() {
    let fixture = Fixture::new();
    let created = fixture.create("game");
    let project = &created["path"];
    for (arguments, said) in [
        (json!({}), "'project' is required"),
        (json!({"project": 5}), "'project' must be a string"),
        (
            json!({"project": project, "headless": "yes"}),
            "'headless' must be a bool",
        ),
        (
            json!({"project": project, "headless": true, "idleTimeoutSeconds": -1}),
            "'idleTimeoutSeconds' must be a whole number",
        ),
        (
            json!({"project": project, "idleTimeoutSeconds": 60}),
            "takes a headless editor",
        ),
    ] {
        let error = refused_start(&fixture, arguments.clone());
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{arguments}");
        assert!(error.message.contains(said), "{arguments}: {}", error.message);
    }
}

#[test]
fn a_folder_that_holds_no_project_is_left_as_it_was() {
    let fixture = Fixture::new();
    let empty = fixture.temp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    for path in ["missing", "empty"] {
        for headless in [true, false] {
            let error = refused_start(&fixture, json!({"project": fixture.path(path), "headless": headless}));
            assert_eq!(error.kind, EditorHostErrorKind::Project, "{path}: {}", error.message);
        }
    }
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    assert!(!fixture.temp.path().join("missing").exists());
}

/// No editor ships with a test program.
#[test]
fn a_start_looks_for_the_editor_that_ships_with_the_running_program() {
    let fixture = Fixture::new();
    let created = fixture.create("game");
    let arguments = json!({"project": created["path"], "headless": true});

    let error = fixture.refused(api::LAUNCHER_EDITOR_START, arguments.clone());

    let beside = std::env::current_exe().unwrap();
    let beside = beside.parent().unwrap().display().to_string();
    assert_eq!(error.kind, EditorHostErrorKind::ExternalTool);
    assert!(error.message.contains(&beside), "{}", error.message);
    let mut request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START);
    request.arguments = start_arguments(arguments);
    assert_eq!(start_editor(&fixture.store, &request).err(), Some(error));
}

impl Fixture {
    /// The folders of the recent projects, the one opened last first.
    fn recent(&self) -> Vec<String> {
        let recent = self.store.load_config().unwrap().config.recent_projects;
        recent
            .iter()
            .map(|record| record.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }
}

#[test]
fn forgetting_the_recent_projects_keeps_every_project_listed() {
    let fixture = Fixture::new();
    for name in ["kept", "gone", "also-kept"] {
        fixture.create(name);
    }
    fs::remove_dir_all(fixture.temp.path().join("projects/gone")).unwrap();
    let listed = fixture.listed();
    let recent = json!({"recentOnly": true});
    assert_eq!(fixture.names(recent.clone()), listed);

    let pruned = fixture.send(api::LAUNCHER_PROJECTS_CLEAR_RECENT, json!({"missingOnly": true}));
    assert_eq!(pruned, EditorHostResponse::success(None));
    assert_eq!(fixture.recent(), ["also-kept", "kept"]);
    assert_eq!(fixture.names(recent.clone()), ["also-kept", "kept"]);
    assert_eq!(fixture.listed(), listed);

    let cleared = fixture.send(api::LAUNCHER_PROJECTS_CLEAR_RECENT, json!({}));
    assert_eq!(cleared, EditorHostResponse::success(None));
    assert!(fixture.recent().is_empty());
    assert!(fixture.names(recent).is_empty());
    assert_eq!(fixture.listed(), listed);
}

#[test]
fn which_projects_to_list_or_forget_is_a_bool() {
    let fixture = Fixture::new();

    for (route, arguments) in [
        (api::LAUNCHER_PROJECTS_LIST, json!({"recentOnly": "yes"})),
        (api::LAUNCHER_PROJECTS_CLEAR_RECENT, json!({"missingOnly": "yes"})),
    ] {
        let error = fixture.refused(route, arguments);
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{route}");
    }
}
