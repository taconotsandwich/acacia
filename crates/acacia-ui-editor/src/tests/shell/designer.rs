use std::sync::Arc;

use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode};
use acacia_core::{AssetId, Entity};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_loader::Handle;
use acacia_ui_mount::systems::ui_canvas_sync_system;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, MountedUIInstance, RenderMode, UICanvas, UICanvasMount, UIDocumentStore,
    UIEventId, UIEventPhase,
};
use acacia_ui_script::{UIActionEvent, UIScriptActionCursor, ui_script_action_publish_system};
use acacia_ui_style::Stylesheet;

use super::{UIDesignerMount, sync_designer_canvas};

#[test]
fn sync_designer_canvas_does_not_request_frame_when_mount_has_error() {
    crate::initialize_editor_registry();
    let mut app = App::new();
    app.world.register_component::<UICanvasMount>("UICanvasMount");
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    app.world.insert_resource(demand);

    let thread = SessionThread::spawn(EditorSession::default).unwrap();
    let session = thread.handle();
    let _ = thread.stop();
    app.world.insert_resource(session);

    let doc = acacia_editor_test_support::ui_documents::document(
        r#"<!DOCTYPE html><html><body><div id="ui-designer-canvas"></div></body></html>"#,
    );
    let host = app.world.spawn();
    let mounted = MountedUIInstance::new(Arc::new(doc), None);
    let target_element = mounted.element_handle("ui-designer-canvas").unwrap();
    let mut store = UIDocumentStore::new();
    store.insert(host, mounted);
    app.world.insert_resource(store);

    let alive_canvas = app.world.spawn();
    app.world.add_component(
        alive_canvas,
        UICanvasMount {
            host,
            element: target_element,
        },
    );
    app.world.insert_resource(UIDesignerMount {
        canvas: Some(alive_canvas),
        path: "assets/ui/hud.html".into(),
        stylesheets_applied: true,
        last_error: Some("load failed".into()),
        reference_resolution: [960.0, 448.0],
        ..UIDesignerMount::default()
    });

    let mut surfaces = EditorSurfaces::default();
    surfaces.ui_designer.request.active = true;
    surfaces.ui_designer.request.canvas_host = Some(host);
    surfaces.ui_designer.request.document_path = "assets/ui/hud.html".into();
    surfaces.ui_designer.request.reference_resolution = [960.0, 448.0];
    surfaces.ui_designer.snapshot.document_path = "assets/ui/hud.html".into();
    surfaces.ui_designer.snapshot.mount_error = Some("load failed".into());
    app.world.insert_resource(surfaces);

    sync_designer_canvas(&mut app.world);
    app.world.resource::<FrameDemand>().take_work();
    sync_designer_canvas(&mut app.world);

    assert!(!app.world.resource::<FrameDemand>().has_update_work());
}

const FIRST_PAGE: &str = r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="first.css"></head>
<body><p id="first-marker">first</p></body></html>"#;

/// [`FIRST_PAGE`] with its marker renamed: the same nodes, another id.
const FIRST_PAGE_REVISED: &str = r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="first.css"></head>
<body><p id="first-revised">first</p></body></html>"#;

const SECOND_PAGE: &str = r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="second.css"></head>
<body><p id="second-marker">second</p></body></html>"#;

const FIRST_CSS: &str = "#first-marker { width: 10px; }";
const SECOND_CSS: &str = "#second-marker { width: 20px; }";

/// The shell document the preview canvas mounts in.
const SHELL: &str = r#"<!DOCTYPE html><html><body><div id="ui-designer-canvas"></div></body></html>"#;

/// A canvas on the primary window showing `document`.
fn shell_canvas(document: acacia_ui_core::CompiledUIDocument) -> UICanvas {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(document));
    UICanvas {
        document_id: handle,
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: 0,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [1280.0, 720.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock: None,
    }
}

/// A designer asked to preview `ui/first.html` of a project on disk, in a
/// world with the canvas sync and the action stream the editor reads, and
/// the project's directory.
fn preview() -> (tempfile::TempDir, SessionThread, App) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let ui = project.path().join("ui");
    std::fs::create_dir_all(&ui).unwrap();
    for (name, contents) in [
        ("first.html", FIRST_PAGE),
        ("first.css", FIRST_CSS),
        ("second.html", SECOND_PAGE),
        ("second.css", SECOND_CSS),
    ] {
        std::fs::write(ui.join(name), contents).unwrap();
    }
    let path = project.path().display().to_string();
    let thread = SessionThread::spawn(move || {
        let mut state = EditorState::default();
        state.set_project("preview", path, "Loaded");
        EditorSession::from_state(state)
    })
    .unwrap();
    // Publish the open project to the snapshot the designer reads.
    thread.handle().with_session(|_| ()).unwrap();

    let mut app = App::new();
    acacia_ui_mount::canvas::register_canvas_components(&mut app.world);
    app.world
        .insert_resource(FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand));
    app.world.insert_resource(UIDocumentStore::new());
    app.world.insert_resource(UIScriptActionCursor::new());
    app.world.register_event::<UIActionEvent>();
    app.world.insert_resource(thread.handle());
    app.world.insert_resource(UIDesignerMount::default());
    let host = app.world.spawn();
    app.world.add_component(
        host,
        shell_canvas(acacia_editor_test_support::ui_documents::document(SHELL)),
    );
    let mut surfaces = EditorSurfaces::default();
    surfaces.ui_designer.request.active = true;
    surfaces.ui_designer.request.canvas_host = Some(host);
    surfaces.ui_designer.request.document_path = "ui/first.html".into();
    surfaces.ui_designer.request.reference_resolution = [960.0, 448.0];
    app.world.insert_resource(surfaces);
    (project, thread, app)
}

/// Run one frame of the designer and the canvas sync, and return the mount
/// actions the editor reads for the preview canvas, in order.
fn frame(app: &mut App) -> Vec<UIEventPhase> {
    sync_designer_canvas(&mut app.world);
    ui_canvas_sync_system(&mut app.world);
    ui_script_action_publish_system(&mut app.world);
    let canvas = app.world.resource::<UIDesignerMount>().canvas;
    app.world
        .read_events::<UIActionEvent>()
        .map(|events| {
            events
                .iter()
                .filter(|event| Some(event.canvas) == canvas && event.what().0 == UIEventId::Mount)
                .map(|event| event.what().1)
                .collect()
        })
        .unwrap_or_default()
}

/// The preview canvas, once the shell has mounted, the first document has
/// mounted on it and its stylesheet has been given to it.
fn previewing_first(app: &mut App) -> Entity {
    assert_eq!(frame(app), [], "the shell mounts");
    assert_eq!(frame(app), [UIEventPhase::Start], "the preview mounts");
    assert_eq!(frame(app), [], "the preview's stylesheet is given to it");
    let canvas = app.world.resource::<UIDesignerMount>().canvas.unwrap();
    assert_eq!(linked_sheets(app, canvas), [parsed(FIRST_CSS)]);
    canvas
}

/// The sheets given to the canvas's stylesheet links, in link order.
fn linked_sheets(app: &App, canvas: Entity) -> Vec<Stylesheet> {
    let store = app.world.resource::<UIDocumentStore>();
    store
        .get(canvas)
        .unwrap()
        .css_handles
        .iter()
        .map(|handle| handle.get().unwrap().stylesheet.clone())
        .collect()
}

fn parsed(css: &str) -> Stylesheet {
    acacia_ui_style::parse_stylesheet_with_diagnostics(css).0
}

/// Previewing another document keeps the canvas and leaves the switch to the
/// canvas sync: the editor reads the old document's mount end and the new
/// one's start, the canvas holds nothing of the old document, and the new
/// one's stylesheet goes to the instance that mounts it.
#[test]
fn previewing_another_document_unmounts_the_old_one_and_mounts_the_new_one() {
    let (_project, thread, mut app) = preview();
    let canvas = previewing_first(&mut app);
    let first = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .document_instance();

    app.world
        .resource_mut::<EditorSurfaces>()
        .ui_designer
        .request
        .document_path = "ui/second.html".into();
    assert_eq!(
        frame(&mut app),
        [UIEventPhase::End, UIEventPhase::Start],
        "the old document unmounts before the new one mounts"
    );
    assert_eq!(app.world.resource::<UIDesignerMount>().canvas, Some(canvas));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_ne!(state.document_instance(), first);
        assert_eq!(state.element_handle("first-marker"), None);
        assert!(state.element_handle("second-marker").is_some());
    }
    assert_eq!(frame(&mut app), []);
    assert_eq!(linked_sheets(&app, canvas), [parsed(SECOND_CSS)]);
    thread.stop().unwrap();
}

/// A new revision of the previewed document replaces it in place, as a hot
/// reload does: the same instance shows the revision, with no mount end or
/// start, and its stylesheet is given to it again.
#[test]
fn a_new_revision_of_the_previewed_document_replaces_it_in_place() {
    let (project, thread, mut app) = preview();
    let canvas = previewing_first(&mut app);
    let first = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .document_instance();

    std::fs::write(project.path().join("ui/first.html"), FIRST_PAGE_REVISED).unwrap();
    assert_eq!(frame(&mut app), [], "a revision does not remount");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.document_instance(), first);
        assert_eq!(state.element_handle("first-marker"), None);
        assert!(state.element_handle("first-revised").is_some());
    }
    assert_eq!(linked_sheets(&app, canvas), [parsed(FIRST_CSS)]);
    thread.stop().unwrap();
}
