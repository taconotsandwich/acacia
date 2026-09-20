use super::*;
use acacia_editor_ui::dock::{DockAction, EditorDock};

#[test]
fn pointer_click_reaches_tabs_through_the_dock_layers() {
    let (mut app, thread, entity) = fixture();
    settle(&mut app);
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let tabs = document.element_handle("dock-tabs").unwrap();
        let tab = document
            .collection_item_handle(
                tabs,
                &acacia_ui::UiSelectionKey::Text("log".into()),
                "dock-tab",
            )
            .unwrap();
        let rect = acacia_ui::presentation_element_rect(&app.world, document, tab).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(&mut app, point);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert_eq!(requests.len(), 1);
    assert!(matches!(&requests[0].action, DockAction::Select(panel) if panel == "log"));
    pointer_frame(&mut app, point, true);
    pointer_frame(&mut app, [point[0] + 20.0, point[1]], true);
    pointer_frame(&mut app, [point[0] + 40.0, point[1]], true);
    pointer_frame(&mut app, [point[0] + 40.0, point[1]], false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    settle(&mut app);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert!(
        matches!(requests.first().map(|request| &request.action), Some(DockAction::BeginPanelDrag { panel, .. }) if panel == "log")
    );
    assert!(matches!(
        requests.last().map(|request| &request.action),
        Some(DockAction::FinishPanelDrag(_))
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn authored_tabs_address_their_panel_and_native_window() {
    let (mut app, thread, entity) = fixture();
    settle(&mut app);
    let source = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let tabs = document.element_handle("dock-tabs").unwrap();
        let tab = document
            .collection_item_handle(
                tabs,
                &acacia_ui::UiSelectionKey::Text("viewport".into()),
                "dock-tab",
            )
            .unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(tab).unwrap())
    };
    finish_field(
        &mut app,
        entity,
        source,
        acacia_ui_api::UiActionKind::Command,
    );
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].window, 0);
    assert!(matches!(&requests[0].action, DockAction::Select(panel) if panel == "viewport"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn dock_projection_hides_unselected_panels_without_destroying_documents() {
    let (mut app, thread, entity) = fixture();
    settle(&mut app);
    {
        let frames = &mut app.world.resource_mut::<EditorDock>().frames;
        let frame = frames.get_mut(&0).unwrap();
        for leaf in &mut frame.leaves {
            if leaf.selected_panel == "viewport" {
                leaf.selected_panel = "game-view".into();
            }
        }
    }
    settle(&mut app);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let panel = document.element_handle("world-panel").unwrap();
    assert!(!document.is_visible_at(document.resolve(panel).unwrap()));
    let bounds = app
        .world
        .resource::<EditorDock>()
        .bounds
        .get(&0)
        .copied()
        .unwrap();
    assert!(bounds[2] > 0.0 && bounds[3] > 0.0);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
