use super::*;
use acacia_editor::state::{BuiltinTool, ToolId};
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

pub(super) fn keys(app: &mut App, edges: &[(&str, bool)]) {
    keys_in(app, PRIMARY_WINDOW_ID, edges);
}

/// Send key edges to `window`, routing its menu shortcuts as the host does
/// before the update that reads them.
pub(super) fn keys_in(app: &mut App, window: acacia_window::WindowId, edges: &[(&str, bool)]) {
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    for (key, pressed) in edges {
        frames.ingest(&WindowEvent {
            id: window,
            kind: WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{key}"),
                pressed: *pressed,
            },
        });
    }
    run_until_idle(app);
}

#[test]
fn world_tools_follow_pointer_focus_and_ignore_text_fields() {
    let (mut app, thread, entity) = service_fixture();
    run_until_idle(&mut app);
    let world = menus::point(&app, entity, "world-input", None);
    click_at(&mut app, world);
    keys(&mut app, &[("KeyE", true), ("KeyE", false)]);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Rotate)
    );
    let status = menus::point(&app, entity, "status", None);
    click_at(&mut app, status);
    keys(&mut app, &[("KeyR", true), ("KeyR", false)]);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Rotate),
        "a press on bare chrome focuses the window root, as Slint's root FocusScope does"
    );
    click_at(&mut app, world);
    let tool = menus::point(&app, entity, "viewport-tool-move", None);
    click_at(&mut app, tool);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Move)
    );
    keys(&mut app, &[("KeyR", true), ("KeyR", false)]);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Scale),
        "the tool pill takes no focus from the World View"
    );
    keys(&mut app, &[("KeyE", true), ("KeyE", false)]);
    let filter = menus::point(&app, entity, "hierarchy-filter", None);
    click_at(&mut app, filter);
    keys(&mut app, &[("KeyR", true), ("KeyR", false)]);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Rotate)
    );
    let scale = menus::point(&app, entity, "viewport-tool-scale", None);
    click_at(&mut app, scale);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Scale)
    );
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap();
    run_until_idle(&mut app);
    click_at(&mut app, world);
    let row = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document
            .collection_item_handle(
                document.element_handle("hierarchy").unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(node),
                "hierarchy-row",
            )
            .unwrap();
        let rect =
            acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(&mut app, row);
    keys(&mut app, &[("KeyE", true), ("KeyE", false)]);
    assert_eq!(
        thread.handle().read().snapshot.active_tool,
        ToolId::from(BuiltinTool::Rotate),
        "a row press leaves the World View its keys, as Slint's row touch area does"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_camera_drag_releases_held_keys_when_a_modal_opens_or_focus_leaves() {
    for modal in [false, true] {
        let (mut app, thread, entity) = service_fixture();
        run_until_idle(&mut app);
        let world = menus::point(&app, entity, "world-input", None);
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, world, &["RightButton"]);
        app.update();
        keys(&mut app, &[("KeyW", true)]);
        assert!(
            thread
                .handle()
                .with_services(|services| services.viewport_input().borrow().fly_dir().z < 0.0)
                .unwrap()
        );
        if modal {
            app.world
                .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
                .dialog_open = true;
        } else {
            app.world
                .resource_mut::<WindowInputFrames>()
                .ingest(&WindowEvent {
                    id: PRIMARY_WINDOW_ID,
                    kind: WindowEventKind::Focused(false),
                });
        }
        app.update();
        assert!(
            thread
                .handle()
                .with_services(|services| {
                    services
                        .viewport_input()
                        .borrow()
                        .fly_dir()
                        .length_squared()
                        == 0.0
                        && services.viewport_input().borrow().drag_mode().is_none()
                        && services.input_focus().borrow().unclaimed()
                })
                .unwrap()
        );
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}

#[test]
fn hidden_world_surfaces_release_input_and_game_profiles_update_the_session() {
    let (mut app, thread, entity) = service_fixture();
    run_until_idle(&mut app);
    let world = menus::point(&app, entity, "world-input", None);
    click_at(&mut app, world);
    {
        let frame = app
            .world
            .resource_mut::<acacia_editor_ui::dock::EditorDock>()
            .frames
            .get_mut(&0)
            .unwrap();
        for leaf in &mut frame.leaves {
            if leaf.selected_panel == "viewport" {
                leaf.selected_panel = "game-view".into();
            }
        }
    }
    run_until_idle(&mut app);
    assert!(
        thread
            .handle()
            .with_services(|services| services.input_focus().borrow().unclaimed())
            .unwrap()
    );
    let surface = app
        .world
        .resource::<acacia_editor_ui::surfaces::EditorSurfaces>();
    assert!(
        !surface
            .targets
            .iter()
            .any(|target| target.kind == acacia_editor_ui::surfaces::SurfaceKind::World)
    );
    assert!(
        surface
            .targets
            .iter()
            .any(|target| target.kind == acacia_editor_ui::surfaces::SurfaceKind::GameView)
    );
    drop(surface);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document.element_handle("game-profile").unwrap();
        let rect =
            acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        assert!(rect.height.get() > 0.0 && rect.width.get() > 0.0);
    }
    viewport_chrome::choose_profile(&mut app, entity, "0");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .game_view
            .profile_index,
        0
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn destroying_the_authored_shell_releases_camera_input() {
    let (mut app, thread, entity) = service_fixture();
    run_until_idle(&mut app);
    let world = menus::point(&app, entity, "world-input", None);
    click_at(&mut app, world);
    assert!(
        !thread
            .handle()
            .with_services(|services| services.input_focus().borrow().unclaimed())
            .unwrap()
    );
    app.shutdown().unwrap();
    assert!(
        thread
            .handle()
            .with_services(|services| services.input_focus().borrow().unclaimed())
            .unwrap()
    );
    thread.stop().unwrap();
}
