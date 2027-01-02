use super::*;
use acacia_graph_editor::graph_surface::GraphSurfaceState;
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_window::WindowInputFrames;

fn canvas(app: &App, entity: acacia_core::Entity) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(
        &app.world,
        document,
        document.element_handle(&app.world, "graph-canvas").unwrap(),
    )
    .unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn drive(app: &mut App, position: [f32; 2], buttons: &[&str]) {
    let mut frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
    app.update();
}

#[test]
fn graph_navigation_selects_pans_zooms_and_frames_without_authoring() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let bounds = canvas(&app, entity);
    click_at(&mut app, [bounds[0] + 90.0, bounds[1] + 72.0]);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .view
            .selection,
        std::collections::BTreeSet::from([acacia_graph::GraphElementId::Node(SOURCE.parse().unwrap())])
    );
    let start = [bounds[0] + 100.0, bounds[1] + 190.0];
    let end = [start[0] + 38.0, start[1] + 24.0];
    drive(&mut app, start, &["MiddleButton"]);
    drive(&mut app, end, &["MiddleButton"]);
    drive(&mut app, end, &[]);
    run_until_idle(&mut app);
    let view = thread
        .handle()
        .read()
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .view
        .clone();
    assert_eq!(view.pan, [-162.0, -176.0]);
    let zoom = menus::point(&app, entity, "graph-zoom-in", None);
    click_at(&mut app, zoom);
    assert!(
        (thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .view
            .zoom
            - 1.2)
            .abs()
            < 0.001
    );
    let node = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let position = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, node).unwrap();
        [rect.x + 40.0, rect.y + 12.0]
    };
    click_at(&mut app, position);
    let canvas_id = app
        .world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle(&app.world, "graph-canvas")
        .unwrap();
    assert_eq!(
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .focused_node,
        Some(canvas_id)
    );
    assert!(
        thread
            .handle()
            .with_services(|services| {
                services
                    .input_focus()
                    .borrow()
                    .graph_focused(&acacia_editor::dock::controller::DockWindow::Main)
            })
            .unwrap()
    );
    viewport::keys(
        &mut app,
        &[
            ("ControlLeft", true),
            ("KeyA", true),
            ("KeyA", false),
            ("ControlLeft", false),
        ],
    );
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .view
            .selection
            .len()
            >= 4
    );
    viewport::keys(&mut app, &[("KeyF", true), ("KeyF", false)]);
    let framed = thread
        .handle()
        .read()
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .view
        .clone();
    assert_ne!(framed.pan, view.pan);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_pan_cancels_on_escape_hide_and_reload() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    for reason in ["escape", "hide", "reload"] {
        let bounds = canvas(&app, entity);
        let start = [bounds[0] + 100.0, bounds[1] + 190.0];
        let end = [start[0] + 70.0, start[1] + 30.0];
        drive(&mut app, start, &["RightButton"]);
        drive(&mut app, end, &["RightButton"]);
        match reason {
            "escape" => viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]),
            "hide" => asset_preview::show(&mut app, "graph", "viewport"),
            "reload" => {
                let handle = app
                    .world
                    .get_component::<UICanvas>(entity)
                    .unwrap()
                    .document_id_handle()
                    .clone();
                assert!(acacia_loader::engine::handle_reload_with(&handle, edited_document()));
                app.world
                    .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
                run_until_idle(&mut app);
            }
            _ => unreachable!(),
        }
        drive(&mut app, end, &[]);
        run_until_idle(&mut app);
        assert_eq!(
            thread
                .handle()
                .read()
                .snapshot
                .graph_panel()
                .graph_editor
                .as_ref()
                .unwrap()
                .view
                .pan,
            [-200.0, -200.0],
            "{reason}"
        );
        if reason == "hide" {
            asset_preview::show(&mut app, "viewport", "graph");
        }
        run_until_idle(&mut app);
    }
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_minimap_recenters_and_snap_and_map_toggles_use_services() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let map = menus::point(&app, entity, "graph-minimap", None);
    click_at(&mut app, map);
    assert_ne!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .view
            .pan,
        [-200.0, -200.0]
    );
    for id in ["graph-snap", "graph-map"] {
        let point = menus::point(&app, entity, id, None);
        click_at(&mut app, point);
    }
    let view = thread
        .handle()
        .with_services(|services| services.domain::<GraphSurfaceState>().view())
        .unwrap();
    assert!(!view.snap_enabled);
    assert!(!view.minimap_visible);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_wheel_zoom_keeps_the_surface_point_under_the_pointer() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let bounds = canvas(&app, entity);
    let local = [90.0, 72.0];
    drive(&mut app, [bounds[0] + local[0], bounds[1] + local[1]], &[]);
    let wheel = |app: &mut App, lines: f32| {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::PointerWheel {
                pointer: acacia_input::PointerId::MOUSE,
                kind: acacia_window::PointerKind::Mouse,
                unit: acacia_window::WindowWheelUnit::Lines,
                phase: acacia_window::WindowWheelPhase::Moved,
                delta_x: 0.0,
                delta_y: lines,
            },
        });
        app.update();
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        run_until_idle(app);
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .view
            .clone()
    };
    // A line down zooms in a step, the way Slint's graph takes a wheel, and a
    // line up zooms back out.
    for (lines, zoom) in [(-1.0, 1.12), (1.0, 1.0)] {
        let view = wheel(&mut app, lines);
        assert!((view.zoom - zoom).abs() < 0.001, "{view:?}");
        for (point, pan) in local.into_iter().zip(view.pan) {
            assert!(((point - pan) / view.zoom - (point + 200.0)).abs() < 0.001);
        }
    }
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_minimap_viewport_moves_vertically_opposite_to_negative_pan_y() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([0.0, 0.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    let vp_rect = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let el = document.element_handle(&app.world, "graph-minimap-viewport").unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, el).unwrap()
    };
    let at_zero = vp_rect(&app);
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([0.0, -200.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    let at_neg = vp_rect(&app);
    assert!(
        at_neg.y > at_zero.y + 1.0,
        "expected minimap viewport y to increase for negative pan_y: at_zero={at_zero:?}, at_neg={at_neg:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
