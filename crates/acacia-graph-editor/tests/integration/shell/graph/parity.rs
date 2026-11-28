//! The graph panel's popovers, menus, ports and wheel as Slint's graph
//! (`panels/graph.slint`, `panels/graph/*.slint`) has them.

use super::*;
use acacia_editor::dock::controller::DockWindow;
use acacia_graph_editor::frame::GraphSessionHandle;
use acacia_graph_editor::graph_surface::GraphSurfaceState;
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_window::{WindowInputFrames, WindowMenuEntry, WindowMenus};

const OUTPUT: &str = "33333333-3333-4333-8333-333333333333";
const INPUT: &str = "55555555-5555-4555-8555-555555555555";

fn element(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    store.get(entity).unwrap().element_handle(id).unwrap()
}

fn center([x, y, width, height]: [f32; 4]) -> [f32; 2] {
    [x + width / 2.0, y + height / 2.0]
}

fn port(app: &App, entity: acacia_core::Entity, id: &str) -> [f32; 4] {
    let dot = item(
        app,
        entity,
        "graph-items",
        &format!("port:{id}"),
        "graph-port-dot",
    );
    rect(app, entity, dot)
}

fn is_open(app: &App, entity: acacia_core::Entity, id: &str) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle(id).unwrap())
            .unwrap(),
    )
}

fn zoom(thread: &SessionThread) -> f32 {
    thread
        .handle()
        .read()
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .view
        .zoom
}

fn focused(app: &App, entity: acacia_core::Entity) -> Option<acacia_ui_api::UiElementId> {
    app.world
        .resource::<acacia_ui::script::UiPresentationSnapshot>()
        .documents()
        .iter()
        .find(|document| document.canvas == entity)
        .unwrap()
        .focused
        .get()
}

fn wheel(app: &mut App, lines: f32, focus_lost: bool) {
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    if focus_lost {
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(false),
        });
    }
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::PointerWheel {
            pointer: acacia_window::WindowPointerId::MOUSE,
            kind: acacia_window::WindowPointerKind::Mouse,
            unit: acacia_window::WindowWheelUnit::Lines,
            phase: acacia_window::WindowWheelPhase::Moved,
            delta_x: 0.0,
            delta_y: lines,
        },
    });
    app.update();
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(app);
}

fn entries(menu: &acacia_window::WindowMenu) -> Vec<(&str, &str)> {
    menu.entries
        .iter()
        .map(|entry| match entry {
            WindowMenuEntry::Item(item) => (item.id.as_str(), item.label.as_str()),
            WindowMenuEntry::Separator => ("", ""),
            _ => ("?", "?"),
        })
        .collect()
}

/// `graph.slint`'s node menu splits copying from the destructive commands
/// with a separator, and its port menu says Disconnect.
#[test]
fn graph_node_and_port_menus_follow_the_slint_declarations() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);
    let node = item(
        &app,
        entity,
        "graph-items",
        &format!("node:{SOURCE}"),
        "graph-node",
    );
    let node = rect(&app, entity, node);
    let output = center(port(&app, entity, OUTPUT));
    for (point, expected) in [
        (
            [node[0] + 40.0, node[1] + 12.0],
            vec![
                ("copy", "Copy"),
                ("duplicate", "Duplicate"),
                ("", ""),
                ("delete", "Delete"),
                ("disconnect", "Disconnect All"),
            ],
        ),
        (output, vec![("disconnect", "Disconnect")]),
    ] {
        for buttons in [&["RightButton"][..], &[][..]] {
            let frames = app.world.resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
            app.update();
        }
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        run_until_idle(&mut app);
        let request = app
            .world
            .resource_mut::<WindowMenus>()
            .take_context_requests()
            .pop()
            .unwrap();
        assert_eq!(entries(&request.menu), expected);
        assert!(app.world.resource_mut::<WindowMenus>().finish_context(
            request.window,
            request.id,
            Ok(None)
        ));
        run_until_idle(&mut app);
    }
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `enum.slint` draws the value list inside the window even where the
/// editor's other menus are native: 200 px wide, a 20 px row per value under
/// the field, the current value in white, the hovered row highlighted.
#[test]
fn graph_enum_values_open_in_a_window_popover_with_native_menus() {
    // A second node holds the other value, so the list offers two.
    let source = std::str::from_utf8(RICH).unwrap()
        .replace("[nodes.properties.factor]", "[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.a\"\n\n[nodes.properties.factor]")
        .replace("authored_size = [180.0, 120.0]", "authored_size = [180.0, 120.0]\n\n[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.b\"");
    let (_temp, mut app, thread, entity, source) = project_fixture_source(source.as_bytes());
    let before = std::fs::read(&source).unwrap();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);
    let field = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:mode"),
        "graph-property-enum",
    );
    let field = rect(&app, entity, field);
    let canvas = focus_canvas(&mut app, entity);
    click_at(&mut app, center(field));
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .take_context_requests()
            .is_empty()
    );
    assert!(is_open(&app, entity, "graph-enum-popup"));
    let popup = rect(&app, entity, element(&app, entity, "graph-enum-popup"));
    for (actual, expected) in popup
        .into_iter()
        .zip([field[0], field[1] + field[3], 200.0, 48.0])
    {
        assert!((actual - expected).abs() < 0.5, "{popup:?} under {field:?}");
    }
    let row = |key: &str| item(&app, entity, "graph-enum-popup", key, "graph-enum-option");
    let first = rect(&app, entity, row("test.mode.a"));
    let second = rect(&app, entity, row("test.mode.b"));
    assert_eq!([first[3], second[1] - first[1]], [20.0, 20.0]);
    let field_text = |app: &App, key: &str, field: &str| {
        super::super::menu_items::row_text(app, entity, "graph-enum-options", key, field)
    };
    assert_eq!(field_text(&app, "test.mode.a", "tone"), "current");
    assert_eq!(field_text(&app, "test.mode.b", "tone"), "");
    pointer_frame(&mut app, center(second), false);
    run_until_idle(&mut app);
    assert_eq!(field_text(&app, "test.mode.b", "class"), "highlighted");
    assert_eq!(field_text(&app, "test.mode.a", "class"), "");
    click_at(&mut app, center(second));
    assert!(!is_open(&app, entity, "graph-enum-popup"));
    assert_eq!(focused(&app, entity), Some(canvas));
    let state = thread.handle().read();
    let node = state
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .document
        .nodes
        .iter()
        .find(|node| node.id.to_string() == SOURCE)
        .unwrap();
    assert_eq!(
        node.properties.get(&"mode".parse().unwrap()),
        Some(&acacia_graph::GraphValue::Enum(
            "test.mode.b".parse().unwrap()
        ))
    );
    drop(state);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `create.slint`: the "+" button creates the typed kind once there is one,
/// hovering a row moves the highlight Return creates, and the box keeps 8 px
/// inside the canvas.
#[test]
fn graph_create_popover_offers_the_exact_kind_follows_hover_and_stays_inside() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let canvas = rect(&app, entity, element(&app, entity, "graph-canvas"));
    // Empty canvas near its right edge, where the popover has no room.
    let point = [canvas[0] + canvas[2] - 30.0, canvas[1] + 35.0];
    for buttons in [&["RightButton"][..], &[][..]] {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
        app.update();
    }
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    let command = item(&app, entity, "graph-context", "create", "menu-command");
    let command = center(rect(&app, entity, command));
    click_at(&mut app, command);
    assert!(is_open(&app, entity, "graph-create-popup"));
    let popup = rect(&app, entity, element(&app, entity, "graph-create-popup"));
    assert!(
        (popup[0] + popup[2] - (canvas[0] + canvas[2] - 8.0)).abs() < 0.5,
        "{popup:?} in {canvas:?}"
    );
    assert!(
        popup[1] + popup[3] <= canvas[1] + canvas[3] - 8.0 + 0.5,
        "{popup:?} in {canvas:?}"
    );
    let exact = element(&app, entity, "graph-create-exact");
    let enabled = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        !document
            .view()
            .is_disabled(document.resolve(exact).unwrap())
    };
    assert!(!enabled(&app));
    let rows = thread
        .handle()
        .with_services(|services| {
            services
                .domain::<GraphSurfaceState>()
                .menu_view(&DockWindow::Main)
        })
        .unwrap()
        .rows;
    assert!(rows.len() >= 2, "{}", rows.len());
    let hovered = item(
        &app,
        entity,
        "graph-create-options",
        &rows[1].kind,
        "graph-create-option",
    );
    let target = center(rect(&app, entity, hovered));
    pointer_frame(&mut app, target, false);
    run_until_idle(&mut app);
    assert_eq!(
        super::super::menu_items::row_text(
            &app,
            entity,
            "graph-create-options",
            &rows[1].kind,
            "class"
        ),
        "highlighted"
    );
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let kinds = |thread: &SessionThread| {
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .iter()
            .map(|node| node.kind.key.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(&thread).len(), 3);
    assert!(kinds(&thread).contains(&rows[1].kind));
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    let create = menus::point(&app, entity, "graph-create", None);
    click_at(&mut app, create);
    let filter = menus::point(&app, entity, "graph-create-filter", None);
    click_at(&mut app, filter);
    app.world
        .resource_mut::<WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
                rows[0].kind.clone(),
            )),
        });
    run_until_idle(&mut app);
    assert!(enabled(&app));
    let target = center(rect(&app, entity, exact));
    click_at(&mut app, target);
    assert_eq!(kinds(&thread).len(), 3);
    assert!(kinds(&thread).contains(&rows[0].kind));
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `toolbar.slint` shows the zoom as text; nothing resets it on a press.
#[test]
fn graph_zoom_readout_is_text_that_takes_no_press() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .with_session(|session| {
            session
                .graphs_mut()
                .set_graph_viewport([-200.0, -200.0], 0.5)
        })
        .unwrap();
    run_until_idle(&mut app);
    let readout = element(&app, entity, "graph-zoom-label");
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(document, readout).as_deref(),
            Ok("50%")
        );
    }
    let target = center(rect(&app, entity, readout));
    click_at(&mut app, target);
    assert_eq!(zoom(&thread), 0.5);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `toolbar.slint` steps the zoom on every click, so two clicks that land in
/// one frame zoom out twice.
#[test]
fn graph_zoom_buttons_step_on_every_click_in_a_frame() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let target = center(rect(&app, entity, element(&app, entity, "graph-zoom-out")));
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    for buttons in [&["LeftButton"][..], &[][..], &["LeftButton"][..], &[][..]] {
        frames.drive_pointer(PRIMARY_WINDOW_ID, target, buttons);
    }
    app.update();
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    assert!(
        (zoom(&thread) - 1.0 / 1.44).abs() < 0.001,
        "{}",
        zoom(&thread)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `toolbar.slint` keeps its buttons at the 24 px icon-button height in a
/// 22 px row, so they reach the bottom rule, which paints over them.
#[test]
fn graph_toolbar_buttons_reach_the_rule_like_slint() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let rule = rect(&app, entity, element(&app, entity, "graph-toolbar-rule"));
    for id in ["graph-create", "graph-zoom-out", "graph-snap"] {
        let [_, y, _, height] = rect(&app, entity, element(&app, entity, id));
        assert_eq!(height, 24.0, "{id}");
        assert_eq!(y + height, rule[1] + rule[3], "{id}");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `node.slint` shows "label : type" above a port after a 450 ms dwell.
#[test]
fn graph_port_tooltip_names_label_and_type_after_its_dwell() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let frame = thread
        .handle()
        .graph_frame(None, None, None)
        .unwrap()
        .panel
        .unwrap()
        .unwrap();
    let projected = frame
        .projection
        .ports
        .iter()
        .find(|port| port.id.to_string() == INPUT)
        .unwrap();
    let expected = format!("{} : {}", projected.label, projected.type_label);
    // The dwell runs on the app's clock.
    app.world.insert_resource(acacia_app::Time::new());
    let target = center(port(&app, entity, INPUT));
    tooltips::rest(&mut app, target);
    for (seconds, shown) in [(0.3, false), (0.2, true)] {
        app.world
            .resource_mut::<acacia_app::Time>()
            .advance_seconds_before_schedule(seconds);
        run_until_idle(&mut app);
        assert_eq!(
            tooltips::shown(&app, entity).map(|(words, _)| words),
            shown.then(|| expected.clone()),
            "after {seconds}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `node.slint` gives the kind the header's last 38 % and right-aligns it,
/// but Slint lays out text that overflows from its start, so an elided kind
/// begins where its box does.
#[test]
fn graph_node_kind_elides_from_its_box_start_like_slint() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let key = format!("node:{SOURCE}");
    let title = rect(
        &app,
        entity,
        item(&app, entity, "graph-items", &key, "graph-node-title"),
    );
    let label = item(&app, entity, "graph-items", &key, "graph-node-kind");
    let kind = rect(&app, entity, label);
    let right = title[0] + title[2] / 0.62;
    assert!(
        (kind[0] + kind[2] - right).abs() < 0.5,
        "{kind:?} {title:?}"
    );
    assert!(kind[0] >= title[0] + title[2] - 0.5, "{kind:?} {title:?}");
    let align = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        format!(
            "{:?}",
            document.style(document.resolve(label).unwrap()).text_align
        )
    };
    assert_eq!(align, "Left");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A port's label is text on the node in `node.slint`: pressing it drags the
/// node instead of drawing a wire.
#[test]
fn graph_port_label_press_drags_its_node() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    thread
        .handle()
        .with_services(|services| {
            services
                .domain::<GraphSurfaceState>()
                .set_snap_enabled(false)
        })
        .unwrap();
    let before = std::fs::read(&source).unwrap();
    let output = port(&app, entity, OUTPUT);
    let start = [output[0] - 30.0, output[1] + output[3] / 2.0];
    let end = [start[0] + 38.0, start[1] + 53.0];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    let state = thread.handle().read();
    let graph = state.snapshot.graph_panel().graph_editor.as_ref().unwrap();
    let node = graph
        .document
        .nodes
        .iter()
        .find(|node| node.id.to_string() == SOURCE)
        .unwrap();
    assert_eq!(node.position, [48.0, 73.0]);
    assert_eq!(graph.document.edges.len(), 1);
    drop(state);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint delivers a wheel to the graph in a frame its window loses focus in,
/// and holds every pointer event, the wheel too, while the context menu is
/// open.
#[test]
fn graph_wheel_zooms_as_focus_leaves_and_not_under_the_context_menu() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let canvas = rect(&app, entity, element(&app, entity, "graph-canvas"));
    let point = [canvas[0] + canvas[2] - 30.0, canvas[1] + 35.0];
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    wheel(&mut app, -1.0, true);
    assert!((zoom(&thread) - 1.12).abs() < 0.001, "{}", zoom(&thread));
    window_focus(&mut app, true);
    run_until_idle(&mut app);
    for buttons in [&["RightButton"][..], &[][..]] {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
        app.update();
    }
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    assert!(is_open(&app, entity, "graph-context"));
    wheel(&mut app, -1.0, false);
    assert!((zoom(&thread) - 1.12).abs() < 0.001, "{}", zoom(&thread));
    assert!(is_open(&app, entity, "graph-context"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `graph.slint` declares the minimap after the marquee, so the minimap
/// paints over a band that runs under it.
#[test]
fn graph_minimap_paints_over_the_marquee_like_slint() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = |id: &str| {
            document
                .resolve(document.element_handle(id).unwrap())
                .unwrap()
        };
        let layers = document.view().children(node("graph-canvas"));
        let order = |id: &str| layers.iter().position(|&child| child == node(id)).unwrap();
        assert!(order("graph-marquee") < order("graph-minimap"));
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
