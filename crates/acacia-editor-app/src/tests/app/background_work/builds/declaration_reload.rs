use crate::EditorBridge;
use acacia_editor::session::EditorJobStatus;

#[derive(Debug, Clone, Copy)]
enum BuildFixture {
    NativePlugins,
    Scripts,
}

use super::*;
use acacia_editor_host::builds::{BuildFollowUp, BuildService};
use std::path::Path;

use acacia_editor::session::InspectorEditorDescriptor;
use acacia_project::native_plugins::play_image::{image_root, ProjectPlayImage};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::path::PathBuf;

use crate::viewport_contract::ViewportRenderer;
use crate::FloatingPanelWindow;
use acacia_editor::dock::controller::DockState;
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::render_coordinator::VisibleRenderers;

const PLUGIN: &str = include_str!("declaration_plugin.rs");
static RELOAD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
mod managed;

struct SoftwarePlatform;

impl Platform for SoftwarePlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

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
             [workspace]\n[dependencies]\nacacia-script-rs = {{ path = {:?}, features = [\"plugin\"] }}\n",
            script_api.to_str().unwrap(),
        ),
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), PLUGIN).unwrap();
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
    tick: BuildSurfaces<'_>,
    services: &Rc<EditorServices>,
    kind: BuildFixture,
) -> EditorJobStatus {
    let start = match kind {
        BuildFixture::NativePlugins => {
            work.start_native_plugins(&mut tick.session.borrow_mut(), BuildFollowUp::None)
        }
        BuildFixture::Scripts => work.start_scripts(&mut tick.session.borrow_mut(), false),
    };
    assert!(start.worker_started, "{:?}", start.result);
    let job_id = start.job_id.unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    while work.is_building() {
        assert!(
            std::time::Instant::now() < deadline,
            "build worker did not settle"
        );
        let mut update = work.poll(&mut tick.session.borrow_mut(), services.render());
        update.complete_extensions(services);
        super::present(update, work.is_building(), BuildSurfaces { ..tick });
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let status = tick
        .session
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
            tick.session.borrow().snapshot().console_entries
        );
    }
    status
}

fn assert_surfaces(
    window: &MainWindow,
    floating: &FloatingPanelWindow,
    session: &Rc<RefCell<EditorSession>>,
    generation: Option<(&str, &str)>,
) {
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
    for bridge in [
        window.global::<EditorBridge>(),
        floating.global::<EditorBridge>(),
    ] {
        let menus = bridge
            .get_managed_menu_items()
            .iter()
            .filter(|entry| entry.command_id.starts_with("shell.reload."))
            .map(|entry| (entry.command_id.to_string(), entry.title.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(menus, expected_menus);
        let nodes = bridge
            .get_node_create_menu_entries()
            .iter()
            .filter(|entry| entry.id.starts_with("shell.reload."))
            .map(|entry| entry.id.to_string())
            .collect::<Vec<_>>();
        assert_eq!(nodes, expected_nodes);
    }
    let snapshot = session.borrow().snapshot();
    let inspectors = snapshot
        .inspector_editors
        .iter()
        .filter(|entry| entry.id.starts_with("shell.reload."))
        .map(|entry| (entry.id.clone(), entry.display_name.clone()))
        .collect::<Vec<_>>();
    let expected_inspectors = generation
        .map(|(id, title)| {
            (
                format!("shell.reload.{id}.inspector"),
                format!("{title} inspector"),
            )
        })
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(inspectors, expected_inspectors);
    assert!(snapshot
        .inspector_editors
        .iter()
        .any(|entry| entry.id == "independent"));
}

struct Shell {
    work: BuildService,
    services: Rc<EditorServices>,
    window: MainWindow,
    floating: FloatingPanelWindow,
    session: Rc<RefCell<EditorSession>>,
    declarations: Rc<RefCell<ManagedEditorDeclarations>>,
    floating_windows: FloatingWindows,
    thumbnails: ThumbnailCache<slint::Image>,
    toasts: ToastQueue,
}

impl Shell {
    fn new(project: &Path) -> Self {
        let (session, _) = EditorSession::open_project(project).unwrap();
        let session = Rc::new(RefCell::new(session));
        session
            .borrow_mut()
            .register_inspector_editor(InspectorEditorDescriptor {
                id: "independent".into(),
                component_type: "ReloadComponent".into(),
                display_name: "Independent registration".into(),
                priority: 20,
            });
        let declarations = Rc::default();
        let (_, logs) = acacia_console::LogCollector::channel();
        let services = Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: session.clone(),
                managed_editor: declarations,
                dock: DockState::new(),
                renderers: VisibleRenderers {
                    viewport: ViewportRenderer::new(1, 1),
                    asset_preview: ViewportRenderer::new(1, 1),
                    game_view: ViewportRenderer::new(1, 1),
                },
                thumbnail_renderer: ViewportRenderer::new(1, 1),
                logs,
            })
            .unwrap(),
        );
        services.initialize_extensions(true).unwrap();
        let declarations = services.managed_editor().clone();
        slint::platform::set_platform(Box::new(SoftwarePlatform)).unwrap();
        let window = MainWindow::new().unwrap();
        let floating = FloatingPanelWindow::new().unwrap();
        let floating_windows = FloatingWindows::new();
        floating_windows.retain_window(floating.clone_strong());
        let thumbnails = crate::thumbnails::create_thumbnail_cache();
        let toasts = ToastQueue::new();
        Self {
            work: BuildService::new(),
            services,
            window,
            floating,
            session,
            declarations,
            floating_windows,
            thumbnails,
            toasts,
        }
    }

    fn rebuild(&mut self, kind: BuildFixture) -> EditorJobStatus {
        run_build(
            &mut self.work,
            BuildSurfaces {
                window: &self.window,
                session: &self.session,
                play_presentation: self.services.play_presentation(),
                managed_editor: &self.declarations,
                floating_windows: &self.floating_windows,
                thumbnails: &self.thumbnails,
                toasts: &self.toasts,
            },
            &self.services,
            kind,
        )
    }

    fn assert_generation(&self, generation: Option<(&str, &str)>) {
        assert_surfaces(&self.window, &self.floating, &self.session, generation);
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.work.shutdown();
        self.services.shutdown_with_host();
        self.floating_windows.release_all_windows();
        let _ = self.window.hide();
    }
}

#[test]
#[ignore = "builds real project Play images and drives headless shell build completions"]
fn project_rebuild_completion_refreshes_declaration_surfaces_without_restart() {
    let _lock = RELOAD_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let project = project();
    let mut shell = Shell::new(project.path());

    assert_eq!(
        shell.rebuild(BuildFixture::NativePlugins),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(Some(("first", "First")));
    let before = shell.session.borrow().snapshot();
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
    assert!(before
        .inspector_editors
        .iter()
        .any(|entry| entry.id == "shell.reload.first.inspector"));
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
    assert!(!shell
        .declarations
        .borrow()
        .loaded_plugin_assemblies
        .iter()
        .any(|plugin| plugin == "shell.reload"));
}
