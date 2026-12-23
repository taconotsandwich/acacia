use std::path::{Path, PathBuf};

use acacia_editor::project::{BuildCancelHandle, BuildScriptsParams};
use acacia_project::native_plugins::editor_image::{self, EditorImage};

use super::*;

#[path = "rust_extensions/agentic.rs"]
mod agentic;

#[path = "rust_extensions/commands.rs"]
mod commands;
#[path = "rust_extensions/gizmos.rs"]
mod gizmos;
#[path = "rust_extensions/inspectors.rs"]
mod inspectors;
#[path = "rust_extensions/processors.rs"]
mod processors;
#[path = "rust_extensions/settings_pages.rs"]
mod settings_pages;
#[path = "rust_extensions/tools.rs"]
mod tools;
#[path = "rust_extensions/window_restart.rs"]
mod window_restart;
#[path = "rust_extensions/windows.rs"]
mod windows;

struct Fixture {
    project: tempfile::TempDir,
    source: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        let plugin = project.path().join("editor");
        std::fs::create_dir_all(plugin.join("src")).unwrap();
        std::fs::write(project.path().join("acacia.toml"),
            "[project]\nname = \"rust-editor\"\nkind = \"tool\"\n[engine.packages]\nenabled = []\n[editor_plugins]\nfixture = { path = \"editor\" }\n").unwrap();
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::write(plugin.join("Cargo.toml"), format!(
            "[package]\nname = \"rust-editor-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia-script-rs = {{ path = {:?} }}\nacacia-editor-rs = {{ path = {:?} }}\n",
            crates.join("acacia-script-rs"), crates.join("acacia-editor-rs"),
        )).unwrap();
        acacia_project::cargo_workspace::write_default(project.path(), &["editor"]).unwrap();
        let source = plugin.join("src/lib.rs");
        let log = project.path().join("calls.txt");
        let fixture = Self { project, source, log };
        fixture.write_source("first");
        fixture
    }

    fn write_source(&self, revision: &str) {
        let source = include_str!("rust_extension_fixture.rs")
            .replace("__LOG_PATH__", &format!("{:?}", self.log))
            .replace("__REVISION__", revision);
        std::fs::write(&self.source, source).unwrap();
    }

    fn build(&self) -> EditorImage {
        assert!(acacia_editor::project::project_builds_scripts(self.project.path()).unwrap());
        let outcome = acacia_editor::project::run_build_scripts_blocking(
            &BuildScriptsParams {
                project_dir: self.project.path().to_owned(),
                role: acacia_asset::RuntimeRole::Client,
            },
            &BuildCancelHandle::new(),
            |_| {},
        )
        .unwrap();
        assert!(outcome.script_assembly_path.is_none());
        EditorImage::load(self.project.path()).unwrap().unwrap()
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn services(&self) -> std::rc::Rc<EditorServices> {
        crate::initialize_editor_registry();
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("rust-editor", self.project.path().display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state))
    }

    fn install(&self, services: &std::rc::Rc<EditorServices>) {
        let _host = services.extension_scope();
        let loaded = crate::managed_editor::load_project_startup_declarations(
            self.project.path(),
            None,
            None,
            None,
            &Default::default(),
            &|| services.retire_rust_editor_for_reload(),
            &crate::managed_editor::NativeLibraries::new,
        )
        .unwrap();
        services.install_extensions(loaded).unwrap();
    }
}

#[test]
fn a_rust_editor_result_puts_each_failure_or_its_error_in_the_console() {
    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(acacia_editor::state::EditorState::default()),
    );
    let before = services.session().borrow().snapshot().console_entries.len();

    services.report_rust_result(Ok(serde_json::json!(["a window failed", "a panel failed"])));
    services.report_rust_result(Err("the editor image is gone".to_string()));
    services.report_rust_result(Ok(serde_json::json!([])));

    let entries = services.session().borrow().snapshot().console_entries[before..].to_vec();
    let error = |message| acacia_editor::state::ConsoleEntry::error(message, "Rust editor extensions");
    assert_eq!(
        entries,
        [
            error("a window failed"),
            error("a panel failed"),
            error("the editor image is gone"),
        ]
    );
}

#[test]
fn a_separate_rust_editor_image_runs_hooks_events_services_and_reload() {
    let fixture = Fixture::new();
    let first = fixture.build();
    let services = fixture.services();
    let load = || fixture.install(&services);
    load();
    assert_eq!(fixture.calls(), ["first:loaded", "first:initialized"]);
    let probe = crate::managed_editor::load_project_startup_declarations(
        fixture.project.path(),
        None,
        None,
        None,
        &Default::default(),
        &|| Ok(()),
        &crate::managed_editor::NativeLibraries::new,
    )
    .unwrap();
    assert_eq!(probe.rust_image.as_ref(), Some(&first));
    drop(probe);
    assert_eq!(fixture.calls(), ["first:loaded", "first:initialized"]);
    {
        let _host = services.extension_scope();
        services
            .editor_events
            .run_hooks(PlayModeHook::ExitingEditMode, services.session());
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
        services.deliver_editor_events();
    }
    assert_eq!(
        fixture.calls(),
        [
            "first:loaded",
            "first:initialized",
            "first:exitingEditMode",
            "first:selection"
        ]
    );

    fixture.write_source("second");
    let second = fixture.build();
    assert_ne!(first.library, second.library);
    load();
    {
        let _host = services.extension_scope();
        services.session().borrow_mut().clear_selection();
        services.deliver_editor_events();
    }
    assert_eq!(
        &fixture.calls()[4..],
        [
            "first:deinitializing",
            "first:unloading",
            "second:loaded",
            "second:initialized",
            "second:selection"
        ]
    );

    let sidecar = std::fs::read(&second.declarations).unwrap();
    std::fs::write(&second.declarations, "invalid declarations").unwrap();
    assert!(
        crate::managed_editor::load_project_startup_declarations(
            fixture.project.path(),
            None,
            None,
            None,
            &Default::default(),
            &|| panic!("An invalid candidate retired the old session"),
            &crate::managed_editor::NativeLibraries::new,
        )
        .is_err()
    );
    assert_eq!(fixture.calls().len(), 9);
    std::fs::write(&second.declarations, sidecar).unwrap();

    std::fs::write(&fixture.source, "not valid Rust").unwrap();
    let manifest = acacia_project::manifest::ProjectManifest::load(fixture.project.path()).unwrap();
    assert!(editor_image::build(fixture.project.path(), &manifest, &|| false).is_err());
    assert_eq!(EditorImage::load(fixture.project.path()).unwrap().unwrap(), second);
    fixture.write_source("forbidden");
    let mut source = std::fs::read_to_string(&fixture.source).unwrap();
    source.push_str("\n#[acacia_script_rs::script::script]\n#[derive(Default, Clone)]\nstruct ForbiddenGame;\n");
    std::fs::write(&fixture.source, source).unwrap();
    let error = editor_image::build(fixture.project.path(), &manifest, &|| false).unwrap_err();
    assert!(
        matches!(
            &error,
            editor_image::EditorImageError::CargoBuildNonZeroExit { stderr, .. }
                if stderr.contains("cannot contain game script callbacks")
        ),
        "{error}"
    );
    assert_eq!(EditorImage::load(fixture.project.path()).unwrap().unwrap(), second);
    services.shutdown_with_host();
    assert_eq!(&fixture.calls()[9..], ["second:deinitializing", "second:unloading"]);
    #[cfg(target_os = "linux")]
    {
        let mappings = std::fs::read_to_string("/proc/self/maps").unwrap();
        assert!(
            !mappings.contains(first.library.to_str().unwrap()),
            "The retired editor image stayed loaded"
        );
        assert!(
            !mappings.contains(second.library.to_str().unwrap()),
            "The shutdown editor image stayed loaded"
        );
    }

    let path = fixture.project.path().join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&path).unwrap();
    manifest.push_str("[native_plugins]\ngame = { path = \"editor\", importers = false }\n");
    std::fs::write(path, manifest).unwrap();
    let manifest = acacia_project::manifest::ProjectManifest::load(fixture.project.path()).unwrap();
    assert!(EditorImage::load(fixture.project.path()).is_err());
    let error = editor_image::build(fixture.project.path(), &manifest, &|| false).unwrap_err();
    assert!(
        matches!(
            &error,
            editor_image::EditorImageError::GameCrateDependency { crate_name }
                if crate_name == "rust-editor-fixture"
        ),
        "{error}"
    );
}
