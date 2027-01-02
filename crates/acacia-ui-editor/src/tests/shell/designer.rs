use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::sync::Arc;

use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_loader::Handle;
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_mount::systems::ui_canvas_sync_system;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, MountedUIInstance, RenderMode, UICanvas, UICanvasMount, UIDocumentStore,
};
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
    let mounted = MountedUIInstance::mount(&mut app.world, host, Arc::new(doc), None);
    let target_element = mounted.element_handle(&app.world, "ui-designer-canvas").unwrap();
    let mut store = UIDocumentStore::new();
    store.insert(host, mounted);
    app.world.insert_resource(store);

    let alive_canvas = app.world.spawn();
    app.world
        .add_component(alive_canvas, UICanvasMount::new(host, target_element));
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
fn shell_canvas(document: acacia_node::NodeAsset) -> UICanvas {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, document));
    UICanvas::default()
        .with_document_id_handle(handle)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(acacia_window::PRIMARY_WINDOW_ID)
        .with_sort_layer(SortLayer::new(0))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(1280.0, 720.0))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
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

/// Run one frame of the designer and the canvas sync, returning the preview
/// canvas's mounted document instance id when mounted.
fn frame(app: &mut App) -> Option<UIDocumentInstanceId> {
    sync_designer_canvas(&mut app.world);
    ui_canvas_sync_system(&mut app.world);
    let canvas = app.world.resource::<UIDesignerMount>().canvas?;
    app.world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .map(MountedUIInstance::document_instance)
}

/// The preview canvas, once the shell has mounted, the first document has
/// mounted on it and its stylesheet has been given to it.
fn previewing_first(app: &mut App) -> Entity {
    assert_eq!(frame(app), None, "the shell mounts");
    let first = frame(app).expect("the preview mounts");
    assert_eq!(frame(app), Some(first), "the preview's stylesheet is given to it");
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
        .map(|handle| acacia_ui_core::engine::stylesheet(&handle.get().unwrap()).clone())
        .collect()
}

fn parsed(css: &str) -> Stylesheet {
    acacia_ui_style::parse_stylesheet_with_diagnostics(css).0
}

/// Previewing another document keeps the canvas and leaves the switch to the
/// canvas sync: the canvas mounts a new document instance, holds nothing of
/// the old document, and the new one's stylesheet goes to the instance that
/// mounts it.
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
    let second = frame(&mut app).expect("the new document mounts");
    assert_ne!(second, first, "the old document unmounts before the new one mounts");
    assert_eq!(app.world.resource::<UIDesignerMount>().canvas, Some(canvas));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_ne!(state.document_instance(), first);
        assert_eq!(state.element_handle(&app.world, "first-marker"), None);
        assert!(state.element_handle(&app.world, "second-marker").is_some());
    }
    assert_eq!(frame(&mut app), Some(second));
    assert_eq!(linked_sheets(&app, canvas), [parsed(SECOND_CSS)]);
    thread.stop().unwrap();
}

/// A new revision of the previewed document replaces it in place, as a hot
/// reload does: the same instance shows the revision and its stylesheet is
/// given to it again.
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
    assert_eq!(frame(&mut app), Some(first), "a revision does not remount");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.document_instance(), first);
        assert_eq!(state.element_handle(&app.world, "first-marker"), None);
        assert!(state.element_handle(&app.world, "first-revised").is_some());
    }
    assert_eq!(linked_sheets(&app, canvas), [parsed(FIRST_CSS)]);
    thread.stop().unwrap();
}
