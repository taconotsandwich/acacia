use super::*;
use acacia_core::WindowId;
use acacia_editor_ui::dock::{DockAction, EditorDock};
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_window::WindowInputFrames;

fn tab_point(app: &App, entity: acacia_core::Entity) -> [f32; 2] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tab = document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "dock-tabs").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text("log".into()),
            "dock-tab",
        )
        .unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, tab).unwrap();
    [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
}

#[test]
fn interrupted_dock_drags_cancel_once_and_late_releases_do_not_select() {
    for interruption in ["escape", "modal", "reload"] {
        let (mut app, thread, entity) = fixture();
        let point = tab_point(&app, entity);
        pointer_frame(&mut app, point, true);
        let moved = [point[0] + 20.0, point[1]];
        pointer_frame(&mut app, moved, true);
        assert!(
            app.world
                .resource::<EditorDock>()
                .requests
                .iter()
                .any(|request| matches!(request.action, DockAction::BeginPanelDrag { .. }))
        );
        app.world.resource_mut::<EditorDock>().requests.clear();
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        match interruption {
            "escape" => viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]),
            "modal" => {
                app.world
                    .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
                    .dialog_open = true
            }
            _ => {
                let handle = app
                    .world
                    .get_component::<UICanvas>(entity)
                    .unwrap()
                    .document_id_handle()
                    .clone();
                assert!(acacia_loader::engine::handle_reload_with(&handle, edited_document()));
                app.world
                    .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
            }
        }
        run_until_idle(&mut app);
        let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
        assert_eq!(requests.len(), 1, "{interruption}");
        assert!(
            matches!(requests[0].action, DockAction::CancelPanelDrag),
            "{interruption}"
        );
        app.world
            .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
            .dialog_open = false;
        pointer_frame(&mut app, moved, false);
        run_until_idle(&mut app);
        assert!(app.world.resource::<EditorDock>().requests.is_empty(), "{interruption}");
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}

#[test]
fn dock_drags_outlive_their_window_focus() {
    // Slint keeps a press its window never had focus for, or loses focus
    // during, and the platform still reports the release to that window.
    for focus_lost_mid_drag in [false, true] {
        let (mut app, thread, entity) = fixture();
        let point = tab_point(&app, entity);
        let moved = [point[0] + 20.0, point[1]];
        let further = [point[0] + 40.0, point[1]];
        if !focus_lost_mid_drag {
            window_focus(&mut app, false);
        }
        pointer_frame(&mut app, point, true);
        pointer_frame(&mut app, moved, true);
        if focus_lost_mid_drag {
            window_focus(&mut app, false);
            run_until_idle(&mut app);
        }
        pointer_frame(&mut app, further, true);
        pointer_frame(&mut app, further, false);
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        run_until_idle(&mut app);
        let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
        assert!(
            matches!(requests.first().map(|request| &request.action), Some(DockAction::BeginPanelDrag { panel, .. }) if panel == "log"),
            "{focus_lost_mid_drag}"
        );
        assert!(
            matches!(requests.last().map(|request| &request.action), Some(DockAction::FinishPanelDrag(position)) if *position == further),
            "{focus_lost_mid_drag}"
        );
        assert!(
            !requests
                .iter()
                .any(|request| matches!(request.action, DockAction::CancelPanelDrag)),
            "{focus_lost_mid_drag}"
        );
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}

#[test]
fn floating_tab_retains_its_window_and_logical_position_outside_its_bounds() {
    let (mut app, thread, entity) = fixture();
    let window = acacia_core::engine::window_id_from_raw(7);
    app.world.resource_mut::<Windows>().states.insert(
        window,
        WindowState {
            id: window,
            width: 2560,
            height: 1440,
            scale_factor: 2.0,
            ..Default::default()
        },
    );
    app.world
        .get_component_mut::<UICanvas>(entity)
        .unwrap()
        .set_target_window(window);
    let mut frame = app.world.resource_mut::<EditorDock>().frames.remove(&0).unwrap();
    frame.owner = acacia_editor::dock::controller::DockWindow::Floating("log".into());
    frame
        .leaves
        .retain(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == "log"));
    frame.leaves[0].tabs.retain(|tab| tab.panel_id == "log");
    frame.leaves[0].selected_panel = "log".into();
    frame.splitters.clear();
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .insert(window.value(), frame);
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let point = tab_point(&app, entity);
    let outside = [-200.0, 150.0];
    for (point, held) in [(point, true), (outside, true), (outside, false)] {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(
            window,
            [point[0] * 2.0, point[1] * 2.0],
            if held { &["LeftButton"] } else { &[] },
        );
        app.update();
    }
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| request.window == window.value()));
    assert!(
        matches!(&requests[0].action, DockAction::BeginPanelDrag { panel, position } if panel == "log" && *position == outside)
    );
    assert!(matches!(requests[1].action, DockAction::FinishPanelDrag(position) if position == outside));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
