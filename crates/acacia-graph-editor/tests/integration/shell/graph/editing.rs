use super::*;
use acacia_graph_editor::graph_surface::GraphSurfaceState;
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent};

fn rect(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) -> [f32; 4] {
    let store = app.world.resource::<UiDocumentStore>();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn property(app: &App, entity: acacia_core::Entity) -> acacia_ui_api::UiElementId {
    item(
        app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:factor"),
        "graph-property-slider-input",
    )
}

pub(super) fn type_at(app: &mut App, position: [f32; 2], value: &str) {
    click_at(app, position);
    viewport::keys(app, &[("End", true), ("End", false)]);
    viewport::keys(
        app,
        &[
            ("ShiftLeft", true),
            ("Home", true),
            ("Home", false),
            ("ShiftLeft", false),
        ],
    );
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Text(WindowTextEvent::Committed(value.into())),
    });
    app.update();
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(app);
}

fn type_property(app: &mut App, entity: acacia_core::Entity, value: &str) {
    let knob = item(
        app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:factor"),
        "graph-property-slider-knob",
    );
    let bounds = rect(app, entity, knob);
    let point = [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0];
    click_at(app, point);
    click_at(app, point);
    let field = property(app, entity);
    let rect = rect(app, entity, field);
    type_at(app, [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0], value);
    let store = app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(entity).unwrap(), field).unwrap(),
        value
    );
}

#[test]
fn graph_node_drag_previews_without_authoring_then_commits_one_undo_step() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    thread
        .handle()
        .with_services(|services| services.domain::<GraphSurfaceState>().set_snap_enabled(false))
        .unwrap();
    let before = std::fs::read(&source).unwrap();
    let node = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let original = rect(&app, entity, node);
    let start = [original[0] + 40.0, original[1] + 12.0];
    let end = [start[0] + 38.0, start[1] + 53.0];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let moved = rect(&app, entity, node);
    assert!((moved[0] - original[0] - 38.0).abs() < 1.0, "{original:?} -> {moved:?}");
    assert!((moved[1] - original[1] - 53.0).abs() < 1.0);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    let after = std::fs::read(&source).unwrap();
    assert_ne!(after, before);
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
    assert_eq!(node.position, [48.0, 73.0]);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    thread.handle().command(|session| session.redo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), after);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `node.slint` strokes the selection border on the node a drag moves,
/// selected or not; only a release selects it.
#[test]
fn an_unselected_node_carries_the_selection_border_while_it_is_dragged() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .with_services(|services| services.domain::<GraphSurfaceState>().set_snap_enabled(false))
        .unwrap();
    let node = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let border = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let style = document.style(document.resolve(node).unwrap());
        let color = style.border_color.top;
        (
            format!("{:?}", style.border_width.left),
            [color.r, color.g, color.b].map(|channel| (channel * 255.0).round() as u8),
        )
    };
    let selection = |thread: &SessionThread| {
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
            .clone()
    };
    assert!(selection(&thread).is_empty());
    assert_eq!(border(&app), ("Px(1.0)".into(), [0; 3]));
    let original = rect(&app, entity, node);
    let start = [original[0] + 40.0, original[1] + 12.0];
    let end = [start[0] + 38.0, start[1] + 53.0];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    assert!(selection(&thread).is_empty(), "a drag selects on release");
    assert_eq!(border(&app), ("Px(2.0)".into(), [0x8a, 0xb8, 0xec]));
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert!(!selection(&thread).is_empty());
    assert_eq!(border(&app), ("Px(2.0)".into(), [0x6e, 0x94, 0xcc]));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_node_drags_outlive_their_window_focus() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    thread
        .handle()
        .with_services(|services| services.domain::<GraphSurfaceState>().set_snap_enabled(false))
        .unwrap();
    // Slint keeps a press its window never had focus for, or loses focus
    // during: either drag moves the node once the release arrives.
    for focus_lost_mid_drag in [false, true] {
        window_focus(&mut app, focus_lost_mid_drag);
        let before = std::fs::read(&source).unwrap();
        let node = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
        let original = rect(&app, entity, node);
        let start = [original[0] + 40.0, original[1] + 12.0];
        let end = [start[0] + 38.0, start[1] + 53.0];
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        run_until_idle(&mut app);
        if focus_lost_mid_drag {
            window_focus(&mut app, false);
            run_until_idle(&mut app);
        }
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
        assert_ne!(std::fs::read(&source).unwrap(), before, "{focus_lost_mid_drag}");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_property_drafts_commit_on_enter_or_blur_and_reject_invalid_values() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    type_property(&mut app, entity, "0.75");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let after = std::fs::read(&source).unwrap();
    assert_ne!(after, before);
    type_property(&mut app, entity, "invalid");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(std::fs::read(&source).unwrap(), after);
    let store = app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(entity).unwrap(), property(&app, entity)).unwrap(),
        "0.75"
    );
    drop(store);
    type_property(&mut app, entity, "0.25");
    // A toolbar button takes no focus from a press, as Slint's does not, so
    // the press that blurs the field is one on the canvas.
    focus_canvas(&mut app, entity);
    let changed = std::fs::read(&source).unwrap();
    assert_ne!(changed, after);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), after);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_property_cancel_and_stale_revision_do_not_author_drafts() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    type_property(&mut app, entity, "0.8");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    type_property(&mut app, entity, "0.9");
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.2")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    run_until_idle(&mut app);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    let store = app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(entity).unwrap(), property(&app, entity)).unwrap(),
        "0.2"
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_vector_channel_shows_the_document_value_once_a_stale_draft_is_dropped() {
    let authored = std::str::from_utf8(RICH).unwrap().replace(
        "[nodes.properties.factor]",
        "[nodes.properties.position]\nkind = \"vec3\"\nvalue = [1.0, 2.0, 3.0]\n\n[nodes.properties.factor]",
    );
    let (_temp, mut app, thread, entity, source) = project_fixture_source(authored.as_bytes());
    let channel = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:position"),
        "graph-property-2",
    );
    let text = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        acacia_ui_mount::presentation_text(store.get(entity).unwrap(), channel).unwrap()
    };
    let shown = text(&app);
    let bounds = rect(&app, entity, channel);
    type_at(
        &mut app,
        [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0],
        "8",
    );
    assert_eq!(text(&app), "8");
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.2")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    run_until_idle(&mut app);
    // The draft was typed against a revision that is gone, so the focused
    // channel gives up what was typed for the value the document has now.
    assert_eq!(text(&app), shown);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    assert_eq!(text(&app), shown);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_palette_creates_at_the_captured_canvas_point_and_is_undoable() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let create = menus::point(&app, entity, "graph-create", None);
    click_at(&mut app, create);
    run_until_idle(&mut app);
    let filter = menus::point(&app, entity, "graph-create-filter", None);
    type_at(&mut app, filter, "acacia.test.node.new");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let state = thread.handle().read();
    let graph = state.snapshot.graph_panel().graph_editor.as_ref().unwrap();
    assert_eq!(graph.document.nodes.len(), 3);
    assert!(
        graph
            .document
            .nodes
            .iter()
            .any(|node| node.kind.key.as_str() == "acacia.test.node.new")
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_port_drag_connects_through_the_shared_authoring_service() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    const OUTPUT: &str = "33333333-3333-4333-8333-333333333333";
    const INPUT: &str = "55555555-5555-4555-8555-555555555555";
    thread
        .handle()
        .command(|session| session.graphs_mut().disconnect_graph_port_edges(OUTPUT).0)
        .unwrap();
    run_until_idle(&mut app);
    let before = std::fs::read(&source).unwrap();
    let point = |app: &App, key: &str| {
        let port = item(app, entity, "graph-items", &format!("port:{key}"), "graph-port-dot");
        let rect = rect(app, entity, port);
        [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]
    };
    let start = point(&app, OUTPUT);
    let end = point(&app, INPUT);
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    pointer_frame(&mut app, end, false);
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
            .document
            .edges
            .len(),
        1
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_boolean_and_vector_controls_edit_typed_properties_and_undo() {
    let authored = std::str::from_utf8(RICH).unwrap().replace(
        "[nodes.properties.factor]", "[nodes.properties.enabled]\nkind = \"bool\"\nvalue = true\n\n[nodes.properties.position]\nkind = \"vec3\"\nvalue = [1.0, 2.0, 3.0]\n\n[nodes.properties.factor]");
    let (_temp, mut app, thread, entity, source) = project_fixture_source(authored.as_bytes());
    let before = std::fs::read(&source).unwrap();
    let toggle = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:enabled"),
        "graph-property-toggle",
    );
    let bounds = rect(&app, entity, toggle);
    click_at(&mut app, [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0]);
    let vector = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:position"),
        "graph-property-2",
    );
    let bounds = rect(&app, entity, vector);
    type_at(
        &mut app,
        [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0],
        "8",
    );
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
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
        node.properties.get(&"enabled".parse().unwrap()),
        Some(&acacia_graph::GraphValue::Bool(false))
    );
    assert_eq!(
        node.properties.get(&"position".parse().unwrap()),
        Some(&acacia_graph::GraphValue::Vec3([1.0, 2.0, 8.0]))
    );
    thread.handle().command(|session| session.undo()).unwrap();
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_node_drag_cancels_when_its_revision_changes() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let node = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let bounds = rect(&app, entity, node);
    let start = [bounds[0] + 40.0, bounds[1] + 12.0];
    let end = [start[0] + 40.0, start[1] + 40.0];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.3")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    let state = thread.handle().read();
    assert_eq!(
        state
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .iter()
            .find(|node| node.id.to_string() == SOURCE)
            .unwrap()
            .position,
        [10.0, 20.0]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_alignment_guides_scale_pixel_nudge_by_zoom() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([-450.0, -450.0], 2.0))
        .unwrap();
    run_until_idle(&mut app);
    let node_el = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let bounds = rect(&app, entity, node_el);
    let start = [bounds[0] + 40.0, bounds[1] + 12.0];
    // Move SOURCE horizontally while staying aligned with OUTPUT at y = 20.0.
    let aligned = [start[0] + 64.0, start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, aligned, true);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    let guides = super::super::activity::rows(&app, entity, "graph-guides");
    assert!(
        !guides.is_empty(),
        "expected alignment guide while aligned with sibling"
    );
    let path = guides[0]
        .field(acacia_ui_api::UiCollectionFieldId::from_name("path"))
        .unwrap()
        .as_text()
        .unwrap()
        .to_owned();
    assert!(path.contains(".25"), "expected 0.5/2.0 = 0.25 offset in path={path}");
    pointer_frame(&mut app, aligned, false);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
