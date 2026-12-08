use std::sync::Arc;

use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode};
use acacia_editor::session::EditorSession;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_ui_mount::{MountedUiInstance, UICanvasMount, UiDocumentStore};

use super::{UiDesignerMount, sync_designer_canvas};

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
        r#"<html><body><div id="ui-designer-canvas"></div></body></html>"#,
    );
    let host = app.world.spawn();
    let mounted = MountedUiInstance::new(Arc::new(doc), None);
    let target_element = mounted.element_handle("ui-designer-canvas").unwrap();
    let mut store = UiDocumentStore::new();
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
    app.world.insert_resource(UiDesignerMount {
        canvas: Some(alive_canvas),
        path: "assets/ui/hud.html".into(),
        stylesheets_applied: true,
        last_error: Some("load failed".into()),
        reference_resolution: [960.0, 448.0],
        ..UiDesignerMount::default()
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
