use acacia_editor::session::EditorJobStatus;

#[derive(Debug, Clone, Copy)]
enum BuildFixture {
    NativePlugins,
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        feature = "editor-package-acacia-ui"
    ))]
    Scripts,
}

use super::*;
use crate::builds::{BuildFollowUp, BuildService};
use crate::managed_editor::ManagedEditorDeclarations;
use std::path::Path;
use std::{cell::RefCell, rc::Rc};

use acacia_project::native_plugins::play_image::{ProjectPlayImage, image_root};
use std::path::PathBuf;

use crate::editor_services::{EditorServiceInputs, EditorServices};
use crate::managed_editor::fixture::MANAGED_TEST_LOCK;
use crate::render_coordinator::VisibleRenderers;
use crate::viewport_contract::ViewportRenderer;
use acacia_editor::dock::controller::DockState;

const PLUGIN: &str = include_str!("declaration_plugin.rs");

#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
#[path = "declaration_reload/managed.rs"]
mod managed;

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"shell-reload\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-rs\"]\n\
         [native_plugins]\nfixture = { path = \"plugin\", importers = false }\n",
    )
    .unwrap();
    let plugin = project.path().join("plugin");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    let script_api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-script-rs")
        .canonicalize()
        .unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        format!(
            "[package]\nname = \"shell-reload-fixture\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [dependencies]\nacacia-script-rs = {{ path = {:?}, features = [\"plugin\"] }}\n",
            script_api.to_str().unwrap(),
        ),
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), PLUGIN).unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugin"]).unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let root = image_root(project.path());
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(target.canonicalize().unwrap(), root.join("target")).unwrap();
    project
}

fn run_build(
    work: &mut BuildService,
    session: &Rc<RefCell<EditorSession>>,
    services: &Rc<EditorServices>,
    kind: BuildFixture,
) -> EditorJobStatus {
    let start = match kind {
        BuildFixture::NativePlugins => {
            work.start_native_plugins(&mut session.borrow_mut(), BuildFollowUp::None)
        }
        #[cfg(all(
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        ))]
        BuildFixture::Scripts => work.start_scripts(&mut session.borrow_mut(), false, false),
    };
    assert!(start.worker_started, "{:?}", start.result);
    let job_id = start.job_id.unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    while work.is_building() {
        assert!(
            std::time::Instant::now() < deadline,
            "build worker did not settle"
        );
        let mut update = work.poll(&mut session.borrow_mut());
        update.complete_script_builds(session, || services.play_presentation().exit());
        work.continue_pending_builds(&mut session.borrow_mut(), &mut update);
        update.complete_extensions(services);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let status = session
        .borrow()
        .jobs()
        .iter()
        .find(|job| job.id == job_id)
        .unwrap()
        .status
        .clone();
    if status == EditorJobStatus::Failed {
        eprintln!(
            "{kind:?} build failed: {:#?}",
            session.borrow().snapshot().console_entries
        );
    }
    status
}

fn assert_surfaces(services: &EditorServices, generation: Option<(&str, &str)>) {
    let expected_menus = generation
        .map(|(id, title)| {
            (
                format!("shell.reload.{id}"),
                format!("Reload/{title} command"),
            )
        })
        .into_iter()
        .collect::<Vec<_>>();
    let expected_nodes = generation
        .map(|(id, _)| format!("shell.reload.{id}.node"))
        .into_iter()
        .collect::<Vec<_>>();
    let declarations =
        crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(services);
    let menus = declarations
        .menus
        .iter()
        .filter(|entry| entry.command_id.starts_with("shell.reload."))
        .map(|entry| (entry.command_id.clone(), entry.title.clone()))
        .collect::<Vec<_>>();
    assert_eq!(menus, expected_menus);
    let nodes = declarations
        .nodes
        .iter()
        .filter(|entry| entry.id.starts_with("shell.reload."))
        .map(|entry| entry.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(nodes, expected_nodes);
    let editors = services
        .managed_editor()
        .borrow()
        .component_editors
        .iter()
        .filter(|entry| entry.editor_type.starts_with("Reload."))
        .map(|entry| entry.editor_type.clone())
        .collect::<Vec<_>>();
    let expected_editors = generation
        .map(|(_, title)| format!("Reload.{title}Editor"))
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(editors, expected_editors);
}

struct BuildFixtureHost {
    work: BuildService,
    services: Rc<EditorServices>,
    session: Rc<RefCell<EditorSession>>,
    declarations: Rc<RefCell<ManagedEditorDeclarations>>,
}

impl BuildFixtureHost {
    fn new(project: &Path) -> Self {
        let (mut session, _) = EditorSession::open_project(project).unwrap();
        // Hosts open projects with a component manifest installed, and node
        // creation entries resolve against it. Install the built-in manifest the
        // shell surfaces fell back to.
        session.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        let session = Rc::new(RefCell::new(session));
        let declarations = Rc::default();
        let (_, logs) = acacia_console::LogCollector::channel();
        let services = Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: session.clone(),
                managed_editor: declarations,
                dock: DockState::new(),
                renderers: VisibleRenderers {
                    viewport: ViewportRenderer::new_without_gpu(1, 1),
                    asset_preview: ViewportRenderer::new_without_gpu(1, 1),
                    game_view: ViewportRenderer::new_without_gpu(1, 1),
                },
                thumbnail_renderer: ViewportRenderer::new_without_gpu(1, 1),
                logs,
            })
            .unwrap(),
        );
        services.initialize_extensions(true).unwrap();
        let declarations = services.managed_editor().clone();
        Self {
            work: BuildService::new(),
            services,
            session,
            declarations,
        }
    }

    fn rebuild(&mut self, kind: BuildFixture) -> EditorJobStatus {
        run_build(&mut self.work, &self.session, &self.services, kind)
    }

    fn assert_generation(&self, generation: Option<(&str, &str)>) {
        assert_surfaces(&self.services, generation);
    }
}

impl Drop for BuildFixtureHost {
    fn drop(&mut self) {
        self.work.shutdown();
        self.services.shutdown_with_host();
    }
}

#[test]
#[ignore = "builds real project Play images and drives editor service build completions"]
fn project_rebuild_completion_refreshes_declaration_surfaces_without_restart() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let project = project();
    let mut shell = BuildFixtureHost::new(project.path());

    assert_eq!(
        shell.rebuild(BuildFixture::NativePlugins),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(Some(("first", "First")));
    // A Rust component editor is metadata only: it installs no hooks.
    assert!(shell.session.borrow().component_editors().is_empty());
    let before = shell.declarations.borrow().clone();
    let source = project.path().join("plugin/src/lib.rs");
    std::fs::write(
        &source,
        PLUGIN.replace("first", "second").replace("First", "Second"),
    )
    .unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::NativePlugins),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(Some(("second", "Second")));
    assert!(
        before
            .component_editors
            .iter()
            .any(|entry| entry.editor_type == "Reload.FirstEditor")
    );
    let active = shell.declarations.borrow().clone();
    let image = ProjectPlayImage::load(project.path()).unwrap();
    let published = std::fs::read(&image.editor_declarations).unwrap();
    let current = std::fs::read(image_root(project.path()).join("current.json")).unwrap();

    std::fs::write(&source, "this is not valid Rust").unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::NativePlugins),
        EditorJobStatus::Failed
    );
    assert_eq!(*shell.declarations.borrow(), active);
    assert_eq!(
        std::fs::read(&image.editor_declarations).unwrap(),
        published
    );
    assert_eq!(
        std::fs::read(image_root(project.path()).join("current.json")).unwrap(),
        current
    );
    shell.assert_generation(Some(("second", "Second")));

    std::fs::write(&source, "").unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::NativePlugins),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(None);
    assert!(
        !shell
            .declarations
            .borrow()
            .loaded_plugin_assemblies
            .iter()
            .any(|plugin| plugin == "shell.reload")
    );
}
