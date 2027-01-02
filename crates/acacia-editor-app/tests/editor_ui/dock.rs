use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector2;
use acacia_editor_ui::dock::{DockAction, EditorDock};
use acacia_ui_mount::engine::UICanvasDocumentHandle;

#[test]
fn pointer_click_reaches_tabs_through_the_dock_layers() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let tabs = document.element_handle(&app.world, "dock-tabs").unwrap();
        let tab = document
            .collection_item_handle(
                &app.world,
                tabs,
                &acacia_ui_mount::UISelectionKey::Text("log".into()),
                "dock-tab",
            )
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, tab).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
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
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
    let source = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let tabs = document.element_handle(&app.world, "dock-tabs").unwrap();
        let tab = document
            .collection_item_handle(
                &app.world,
                tabs,
                &acacia_ui_mount::UISelectionKey::Text("viewport".into()),
                "dock-tab",
            )
            .unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, tab).unwrap())
    };
    finish_field(
        &mut app,
        entity,
        source,
        acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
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
    run_until_idle(&mut app);
    {
        let frames = &mut app.world.resource_mut::<EditorDock>().frames;
        let frame = frames.get_mut(&0).unwrap();
        for leaf in &mut frame.leaves {
            if leaf.selected_panel == "viewport" {
                leaf.selected_panel = "game-view".into();
            }
        }
    }
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let panel = document.element_handle(&app.world, "world-panel").unwrap();
    assert!(document.is_hidden_at(&app.world, document.resolve(&app.world, panel).unwrap()));
    let bounds = app.world.resource::<EditorDock>().bounds.get(&0).copied().unwrap();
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
    let error = "Fixture window failed during CreateGui";
    app.world
        .resource_mut::<EditorAuthoring>()
        .declarations
        .windows
        .push(RegisteredWindowView {
            id: "fixture.window".into(),
            error: Some(error.into()),
            ..Default::default()
        });
    let rect = {
        let mut editor_dock = app.world.resource_mut::<EditorDock>();
        let frame = editor_dock.frames.get_mut(&0).unwrap();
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
    run_until_idle(&mut app);
    let (panel, message) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let collection = document.element_handle(&app.world, "dock-extensions").unwrap();
        let key = acacia_ui_mount::UISelectionKey::Text("fixture.window".into());
        let panel = document
            .collection_item_handle(&app.world, collection, &key, "dock-extension")
            .unwrap();
        let message = document
            .collection_item_handle(&app.world, collection, &key, "dock-extension-error")
            .unwrap();
        let bounds = acacia_ui_mount::presentation_element_rect(&app.world, document, panel).unwrap();
        let area = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "dock-area").unwrap(),
        )
        .unwrap();
        assert!((bounds.x - area.x - rect[0]).abs() < 1.0);
        assert!((bounds.y - area.y - rect[1]).abs() < 1.0);
        assert!((bounds.width.get() - rect[2]).abs() < 1.0);
        assert!((bounds.height.get() - rect[3]).abs() < 1.0);
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, message).as_deref(),
            Ok(error)
        );
        assert!(!document.is_hidden_at(&app.world, document.resolve(&app.world, message).unwrap()));
        (panel, message)
    };
    app.world.resource_mut::<EditorAuthoring>().declarations.windows[0].error = None;
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(document.resolve(&app.world, panel).is_ok());
    assert!(document.is_hidden_at(&app.world, document.resolve(&app.world, message).unwrap()));
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Open `panel` in a native window of its own the way the host does: the
/// window, a frame that fills it until the document reports its dock area, and
/// a canvas that shows the editor document there.
fn open_panel_window(
    app: &mut App,
    main: acacia_core::Entity,
    panel: &str,
) -> (acacia_core::WindowId, acacia_core::Entity) {
    use acacia_editor::dock::controller::DockWindow;

    let window = acacia_core::engine::window_id_from_raw(7);
    app.world.resource_mut::<Windows>().states.insert(
        window,
        WindowState {
            id: window,
            width: 520,
            height: 620,
            ..Default::default()
        },
    );
    let mut frame = app.world.resource::<EditorDock>().frames[&0].clone();
    frame.owner = DockWindow::Floating(panel.into());
    frame
        .leaves
        .retain(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel));
    let leaf = &mut frame.leaves[0];
    leaf.tabs.retain(|tab| tab.panel_id == panel);
    leaf.selected_panel = panel.into();
    (leaf.x, leaf.y, leaf.w, leaf.h) = (0.0, 0.0, 520.0, 620.0);
    frame.splitters.clear();
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .insert(window.value(), frame);
    let document = app
        .world
        .get_component::<UICanvas>(main)
        .unwrap()
        .document_id_handle()
        .clone();
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(window)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(520.0, 620.0))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    let mut scripts = acacia_script_fields::PendingScriptFields::default();
    scripts.insert_authored_fields_with_enabled(
        "acacia_editor_ui::EditorShell".to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    app.world.add_component(canvas, scripts);
    acacia_runtime::NativeScriptHost::attach_authored(app).unwrap();
    (window, canvas)
}

#[test]
fn a_new_panel_window_shows_nothing_until_it_is_laid_out() {
    let (mut app, thread, main) = fixture();
    let (_, canvas) = open_panel_window(&mut app, main, "inspector");

    // Once the window's document is mounted and described: whether a reader
    // perceives its dock-back button, which only a panel window shows.
    let redock_shown = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas)?;
        let button = document.element_handle(&app.world, "dock-redock")?;
        let semantics = document.semantics();
        (!semantics.is_empty()).then(|| semantics.get(button).is_some())
    };
    for _ in 0..3 {
        if redock_shown(&app).is_some() {
            break;
        }
        app.update();
    }
    assert_eq!(
        redock_shown(&app),
        Some(false),
        "the window shows none of the document before the shell lays it out"
    );
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(redock_shown(&app), Some(true), "the laid-out window shows its panel");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn each_window_keeps_its_own_hover() {
    let (mut app, thread, main) = fixture();
    run_until_idle(&mut app);
    let (window, canvas) = open_panel_window(&mut app, main, "inspector");
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let hovered = |app: &App, entity: acacia_core::Entity| {
        let store = app.world.resource::<UIDocumentStore>();
        store.get(entity).unwrap().hovered_node
    };
    let leave = |app: &mut App, window: acacia_core::WindowId| {
        let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::PointerLeft {
                pointer: acacia_input::PointerId::MOUSE,
                ends_press: false,
            },
        });
        app.update();
        run_until_idle(app);
    };
    let tab_center = |app: &App, panel: &str| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(main).unwrap();
        let tabs = document.element_handle(&app.world, "dock-tabs").unwrap();
        let key = acacia_ui_mount::UISelectionKey::Text(panel.into());
        let tab = document
            .collection_item_handle(&app.world, tabs, &key, "dock-tab")
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, tab).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    let (button, redock) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        let handle = document.element_handle(&app.world, "dock-redock").unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, handle).unwrap();
        (
            document.resolve(&app.world, handle).unwrap(),
            [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0],
        )
    };

    let log = tab_center(&app, "log");
    pointer_frame(&mut app, log, false);
    run_until_idle(&mut app);
    let main_hover = hovered(&app, main);
    assert!(main_hover.is_some(), "the pointer rests on the Log tab");

    // The pointer moves into the panel window, onto its dock-back button.
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(window, redock, &[]);
    app.update();
    run_until_idle(&mut app);
    let redock_hovered = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        acacia_ui_mount::UIWorldViews::new(&app.world)
            .tree(document)
            .pseudo_state(button)
            .contains(acacia_ui_style::PseudoState::HOVER)
    };
    let panel_hover = hovered(&app, canvas);
    assert!(panel_hover.is_some() && redock_hovered(&app));
    assert_eq!(
        hovered(&app, main),
        main_hover,
        "a pointer in the panel window does not move the main window's hover"
    );
    // The pointer left the main window to get here, which ends that window's
    // hover and no other.
    leave(&mut app, PRIMARY_WINDOW_ID);
    assert_eq!(hovered(&app, main), None);
    assert_eq!(hovered(&app, canvas), panel_hover);
    assert!(redock_hovered(&app));

    // And back in the main window, onto the Viewport tab.
    let viewport = tab_center(&app, "viewport");
    pointer_frame(&mut app, viewport, false);
    run_until_idle(&mut app);
    assert!(hovered(&app, main).is_some() && hovered(&app, main) != main_hover);
    assert_eq!(
        hovered(&app, canvas),
        panel_hover,
        "a pointer in the main window does not move the panel window's hover"
    );
    leave(&mut app, window);
    assert_eq!(hovered(&app, canvas), None);
    assert!(hovered(&app, main).is_some());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A panel window's tab names its panel, and its dock-back button says
/// where it puts the panel, as Slint's floating window does.
#[test]
fn a_panel_window_names_its_panel_and_offers_to_dock_it_back() {
    let (mut app, thread, main) = fixture();
    run_until_idle(&mut app);
    let (window, canvas) = open_panel_window(&mut app, main, "inspector");
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let rest = |app: &mut App, element: acacia_core::Entity| {
        let point = hierarchy::center(app, canvas, element);
        let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(window, point, &[]);
        app.update();
        run_until_idle(app);
        tooltips::shown(app, canvas).map(|(words, _)| words)
    };
    let (redock, tab) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        let tabs = document.element_handle(&app.world, "dock-tabs").unwrap();
        let key = acacia_ui_mount::UISelectionKey::Text("inspector".into());
        (
            document.element_handle(&app.world, "dock-redock").unwrap(),
            document
                .collection_item_handle(&app.world, tabs, &key, "dock-tab")
                .unwrap(),
        )
    };
    assert_eq!(
        rest(&mut app, redock).as_deref(),
        Some("Dock Inspector back into the main window")
    );
    assert_eq!(rest(&mut app, tab).as_deref(), Some("Inspector"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A panel window's header is Slint's: one 180 px tab, with the dock-back
/// button over its right end, and no row of buttons above it.
#[test]
fn a_panel_window_heads_its_panel_with_one_wide_tab_and_the_dock_back_button() {
    let (mut app, thread, main) = fixture();
    run_until_idle(&mut app);
    let (_, canvas) = open_panel_window(&mut app, main, "inspector");
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let rect = |element| {
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [rect.x, rect.y, rect.width.get(), rect.height.get()]
    };
    let tabs = document.element_handle(&app.world, "dock-tabs").unwrap();
    let key = acacia_ui_mount::UISelectionKey::Text("inspector".into());
    let tab = rect(
        document
            .collection_item_handle(&app.world, tabs, &key, "dock-tab")
            .unwrap(),
    );
    let redock = rect(document.element_handle(&app.world, "dock-redock").unwrap());
    assert_eq!(tab[2], 180.0);
    // The one tab is the window's active tab, in the panel surface fill.
    let held = document
        .collection_item_handle(&app.world, tabs, &key, "dock-tab")
        .unwrap();
    let fill = document
        .style(&app.world, document.resolve(&app.world, held).unwrap())
        .background_color;
    let panel_r = f32::from(acacia_editor_theme::PANEL_BG.red) / 255.0;
    assert!((fill.r() - panel_r).abs() < 0.002, "{}", fill.r() * 255.0);
    assert_eq!(
        [redock[0] - tab[0], redock[1] - tab[1], redock[2], redock[3]],
        [148.0, 0.0, 28.0, 24.0]
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
