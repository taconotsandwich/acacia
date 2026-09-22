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

#[test]
fn extension_panels_show_lifecycle_errors_inside_their_selected_dock_bounds() {
    use acacia_editor_host::managed_editor::presentation::RegisteredWindowView;
    use acacia_editor_ui::authoring::EditorAuthoring;
    let (mut app, thread, entity) = fixture();
    let error = "Fixture window failed during CreateGUI";
    app.world
        .resource_mut::<EditorAuthoring>()
        .declarations
        .windows
        .push(RegisteredWindowView {
            id: "fixture.window".into(),
            error: Some(error.into()),
        });
    let rect = {
        let frame = app
            .world
            .resource_mut::<EditorDock>()
            .frames
            .get_mut(&0)
            .unwrap();
        let leaf = frame
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == "viewport")
            .unwrap();
        leaf.selected_panel = "fixture.window".into();
        leaf.selected_panel_known = false;
        [
            leaf.x,
            leaf.y + acacia_editor_theme::TAB_HEIGHT,
            leaf.w,
            leaf.h - acacia_editor_theme::TAB_HEIGHT,
        ]
    };
    settle(&mut app);
    let (panel, message) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let collection = document.element_handle("dock-extensions").unwrap();
        let key = acacia_ui::UiSelectionKey::Text("fixture.window".into());
        let panel = document
            .collection_item_handle(collection, &key, "dock-extension")
            .unwrap();
        let message = document
            .collection_item_handle(collection, &key, "dock-extension-error")
            .unwrap();
        let bounds = acacia_ui::presentation_element_rect(&app.world, document, panel).unwrap();
        let area = acacia_ui::presentation_element_rect(
            &app.world,
            document,
            document.element_handle("dock-area").unwrap(),
        )
        .unwrap();
        assert!((bounds.x - area.x - rect[0]).abs() < 1.0);
        assert!((bounds.y - area.y - rect[1]).abs() < 1.0);
        assert!((bounds.width.get() - rect[2]).abs() < 1.0);
        assert!((bounds.height.get() - rect[3]).abs() < 1.0);
        assert_eq!(
            acacia_ui::presentation_text(document, message).as_deref(),
            Ok(error)
        );
        assert!(document.is_visible_at(document.resolve(message).unwrap()));
        (panel, message)
    };
    app.world
        .resource_mut::<EditorAuthoring>()
        .declarations
        .windows[0]
        .error = None;
    settle(&mut app);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(document.resolve(panel).is_ok());
    assert!(!document.is_visible_at(document.resolve(message).unwrap()));
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
