use super::*;
use acacia_editor_ui::dock::{DockAction, EditorDock};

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
