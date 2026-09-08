use super::*;

use acacia_editor::session::InspectorEditorDescriptor;
use acacia_project::native_plugins::play_image::{image_root, ProjectPlayImage};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::Model;
use std::path::PathBuf;

use crate::app::managed_declarations::load_project_editor_declarations;
use crate::app::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::dock::bind::DockState;
use crate::viewport_contract::ViewportRenderer;
use crate::FloatingPanelWindow;

const PLUGIN: &str = include_str!("declaration_plugin.rs");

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
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        let root = image_root(project.path());
        std::fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(
            PathBuf::from(target).canonicalize().unwrap(),
            root.join("target"),
        )
        .unwrap();
    }
    project
}

fn run_build(work: &mut BuildWork, tick: BuildTick<'_>) -> EditorJobStatus {
    let start = work.start_native_plugin_build(
        tick.window,
        tick.session,
        tick.floating_windows,
        tick.thumbnails,
        false,
        false,
    );
    assert!(start.worker_started, "{:?}", start.result);
    let job_id = start.job_id.unwrap();
    work.active
        .as_mut()
        .unwrap()
        .worker
        .take()
        .unwrap()
        .join()
        .expect("production native build worker must settle");
    let session = Rc::clone(tick.session);
    work.tick(tick);
    assert!(
        work.active.is_none(),
        "completion must release the build lease"
    );
    job_status(&session, job_id).unwrap()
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

#[test]
#[ignore = "builds real project Play images and drives headless shell build completions"]
fn project_rebuild_completion_refreshes_declaration_surfaces_without_restart() {
    let project = project();
    let (session, _) = EditorSession::open_project(project.path()).unwrap();
    let session = Rc::new(RefCell::new(session));
    session
        .borrow_mut()
        .register_inspector_editor(InspectorEditorDescriptor {
            id: "independent".into(),
            component_type: "ReloadComponent".into(),
            display_name: "Independent registration".into(),
            priority: 20,
        });
    let declarations = Rc::new(RefCell::new(
        load_project_editor_declarations(project.path(), None).unwrap(),
    ));
    let render = RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        0,
    );
    slint::platform::set_platform(Box::new(SoftwarePlatform)).unwrap();
    let window = MainWindow::new().unwrap();
    let floating = FloatingPanelWindow::new().unwrap();
    let floating_windows = FloatingWindows::new();
    floating_windows.retain_window(floating.clone_strong());
    let dock = Rc::new(RefCell::new(DockState::new()));
    let play = PlayPresentation::new(&session, &render, &dock);
    let thumbnails = ThumbnailCache::new();
    let toasts = ToastQueue::new();
    let mut work = BuildWork::new();
    let mut rebuild = || {
        run_build(
            &mut work,
            BuildTick {
                window: &window,
                session: &session,
                play_presentation: &play,
                managed_editor: &declarations,
                floating_windows: &floating_windows,
                thumbnails: &thumbnails,
                toasts: &toasts,
            },
        )
    };

    assert_eq!(rebuild(), EditorJobStatus::Succeeded);
    assert_surfaces(&window, &floating, &session, Some(("first", "First")));
    let before = session.borrow().snapshot();
    let source = project.path().join("plugin/src/lib.rs");
    std::fs::write(
        &source,
        PLUGIN.replace("first", "second").replace("First", "Second"),
    )
    .unwrap();
    assert_eq!(rebuild(), EditorJobStatus::Succeeded);
    assert_surfaces(&window, &floating, &session, Some(("second", "Second")));
    assert!(before
        .inspector_editors
        .iter()
        .any(|entry| entry.id == "shell.reload.first.inspector"));
    let active = declarations.borrow().clone();
    let image = ProjectPlayImage::load(project.path()).unwrap();
    let published = std::fs::read(&image.editor_declarations).unwrap();
    let current = std::fs::read(image_root(project.path()).join("current.json")).unwrap();

    std::fs::write(&source, "this is not valid Rust").unwrap();
    assert_eq!(rebuild(), EditorJobStatus::Failed);
    assert_eq!(*declarations.borrow(), active);
    assert_eq!(
        std::fs::read(&image.editor_declarations).unwrap(),
        published
    );
    assert_eq!(
        std::fs::read(image_root(project.path()).join("current.json")).unwrap(),
        current
    );
    assert_surfaces(&window, &floating, &session, Some(("second", "Second")));

    std::fs::write(&source, "").unwrap();
    assert_eq!(rebuild(), EditorJobStatus::Succeeded);
    assert_surfaces(&window, &floating, &session, None);
    assert!(!declarations
        .borrow()
        .plugins
        .iter()
        .any(|plugin| plugin == "shell.reload"));
    work.shutdown();
    floating_windows.release_all_windows();
    window.hide().unwrap();
}
