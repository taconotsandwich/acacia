use super::*;
use acacia_graph_editor::frame::GraphSessionHandle;
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_window::WindowInputFrames;

const OUTPUT: &str = "33333333-3333-4333-8333-333333333333";
const INPUT: &str = "55555555-5555-4555-8555-555555555555";
const PREVIEW: &str = "abababab-abab-4bab-8bab-abababababab";

#[test]
fn clicking_a_graph_slider_knob_preserves_values_between_screen_pixels() {
    let authored = std::str::from_utf8(RICH)
        .unwrap()
        .replace("value = 0.5", "value = 0.75321");
    let (_temp, mut app, thread, entity, source) = project_fixture_source(authored.as_bytes());
    let before = std::fs::read_to_string(&source).unwrap();
    let knob = slider_thumb_center(&app, entity, &format!("property:{SOURCE}:factor"));
    click_at(&mut app, knob);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), before);
    viewport::keys(&mut app, &[("ArrowRight", true), ("ArrowRight", false)]);
    assert!((factor(&thread) - 0.76321).abs() < 0.00001);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn point(app: &App, entity: acacia_core::Entity, key: &str, local: &str) -> [f32; 2] {
    let element = item(app, entity, "graph-items", key, local);
    let store = app.world.resource::<UIDocumentStore>();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element).unwrap();
    [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
}

fn factor(thread: &SessionThread) -> f64 {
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
    let acacia_graph::GraphValue::F64(value) = node.properties.get(&"factor".parse().unwrap()).unwrap() else {
        panic!("float property")
    };
    *value
}

#[test]
fn graph_slider_previews_then_commits_one_undo_and_accepts_keyboard_steps() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let key = format!("property:{SOURCE}:factor");
    let before = std::fs::read_to_string(&source).unwrap();
    let start = slider_thumb_center(&app, entity, &key);
    let end = [start[0] + 200.0, start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), before);
    assert!(slider_thumb_center(&app, entity, &key)[0] > start[0] + 20.0);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_eq!(factor(&thread), 1.0);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), before);
    viewport::keys(&mut app, &[("ArrowRight", true), ("ArrowRight", false)]);
    assert!((factor(&thread) - 0.51).abs() < 0.00001);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_slider_cancels_escape_hide_and_document_reload() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read_to_string(&source).unwrap();
    let key = format!("property:{SOURCE}:factor");
    for reason in ["escape", "hide", "reload"] {
        let start = slider_thumb_center(&app, entity, &key);
        let end = [start[0] + 120.0, start[1]];
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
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
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, start, false);
        run_until_idle(&mut app);
        assert_eq!(std::fs::read_to_string(&source).unwrap(), before, "{reason}");
        if reason == "hide" {
            asset_preview::show(&mut app, "viewport", "graph");
        }
        run_until_idle(&mut app);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_ports_show_compatibility_and_expire_rejection_feedback_without_authoring() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read_to_string(&source).unwrap();
    let start = point(&app, entity, &format!("port:{OUTPUT}"), "graph-port-dot");
    let end = point(&app, entity, &format!("port:{PREVIEW}"), "graph-port-dot");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(&mut app);
    let frame = thread
        .handle()
        .graph_frame(None, None, Some(OUTPUT.into()), false, false)
        .unwrap();
    assert_eq!(frame.compatible_ports, vec![INPUT.to_owned()]);
    // Opacity paints only the box that carries it, so the dim must land on
    // the dot and the label that `node.slint` fades with its port cell.
    for (port, opacity) in [(INPUT, 1.0), (OUTPUT, 1.0), (PREVIEW, 0.4)] {
        for local in ["graph-port-dot", "graph-port-label"] {
            let painted = item(&app, entity, "graph-items", &format!("port:{port}"), local);
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(entity).unwrap();
            assert_eq!(
                document
                    .style(&app.world, document.resolve(&app.world, painted).unwrap())
                    .opacity,
                opacity,
                "{port} {local}"
            );
        }
    }
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    let dot = item(
        &app,
        entity,
        "graph-items",
        &format!("port:{PREVIEW}"),
        "graph-port-dot",
    );
    let border = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .style(&app.world, document.resolve(&app.world, dot).unwrap())
            .border_color
            .top
    };
    let rejected = border(&app);
    assert!(rejected.r() > 0.9 && rejected.g() < 0.5, "{rejected:?}");
    wait(&mut app, 1.0);
    assert_ne!(border(&app), rejected);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `node.slint` rings a port in a 1.5 px stroke: the dot's border style is
/// `solid`, so the ring has width, and so has the node's own border.
#[test]
fn graph_port_dots_and_nodes_paint_their_border_ring() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let ring = |app: &App, key: String, local: &str| {
        let element = item(app, entity, "graph-items", &key, local);
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let style = document.style(&app.world, document.resolve(&app.world, element).unwrap());
        (
            format!("{:?}", style.border_width.left),
            format!("{:?}", style.border_style.left),
        )
    };
    for port in [INPUT, OUTPUT] {
        assert_eq!(
            ring(&app, format!("port:{port}"), "graph-port-dot"),
            ("Px(1.5)".to_owned(), "Solid".to_owned()),
            "{port}"
        );
    }
    assert_eq!(
        ring(&app, format!("node:{SOURCE}"), "graph-node"),
        ("Px(1.0)".to_owned(), "Solid".to_owned())
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_zoomed_out_ports_keep_ten_pixel_targets_for_connection_drops() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .command(|session| session.graphs_mut().disconnect_graph_port_edges(OUTPUT).0)
        .unwrap();
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-50.0, -50.0], 0.5))
        .unwrap();
    run_until_idle(&mut app);
    let start = point(&app, entity, &format!("port:{OUTPUT}"), "graph-port-dot");
    let mut end = point(&app, entity, &format!("port:{INPUT}"), "graph-port-dot");
    let dot = item(&app, entity, "graph-items", &format!("port:{INPUT}"), "graph-port-dot");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), dot).unwrap();
        assert!((rect.width.get() - 10.0).abs() < 0.1);
        assert!((rect.height.get() - 10.0).abs() < 0.1);
    }
    end[0] -= 4.0;
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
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
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Tab walks a vector property's channels and passes over the checkbox and
/// dropdown on either side, as Slint's graph node controls take no focus. A
/// node lists its properties by name, so `mode` and `visible` flank `position`.
#[test]
fn graph_tab_passes_over_checkboxes_and_dropdowns() {
    let authored = std::str::from_utf8(RICH).unwrap().replace(
        "[nodes.properties.factor]",
        "[nodes.properties.visible]\nkind = \"bool\"\nvalue = true\n\n\
         [nodes.properties.position]\nkind = \"vec3\"\nvalue = [1.0, 2.0, 3.0]\n\n\
         [nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.a\"\n\n\
         [nodes.properties.factor]",
    );
    let (_temp, mut app, thread, entity, _source) = project_fixture_source(authored.as_bytes());
    let control = |app: &App, property: &str, local: &str| {
        item(
            app,
            entity,
            "graph-items",
            &format!("property:{SOURCE}:{property}"),
            local,
        )
    };
    let skipped = [
        control(&app, "visible", "graph-property-toggle"),
        control(&app, "mode", "graph-property-enum"),
    ];
    let channels: Vec<_> = (0..3)
        .map(|axis| control(&app, "position", &format!("graph-property-{axis}")))
        .collect();
    let focused = |app: &App| {
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .focused_node
    };
    let first = point(&app, entity, &format!("property:{SOURCE}:position"), "graph-property-0");
    let tab = |app: &mut App| viewport::keys(app, &[("Tab", true), ("Tab", false)]);
    let shift_tab = |app: &mut App| {
        viewport::keys(app, &[("ShiftLeft", true), ("Tab", true)]);
        viewport::keys(app, &[("Tab", false), ("ShiftLeft", false)]);
    };
    let left_the_property = |landed: Option<acacia_core::Entity>| {
        landed.is_some_and(|element| !channels.contains(&element) && !skipped.contains(&element))
    };
    click_at(&mut app, first);
    assert_eq!(focused(&app), Some(channels[0]));
    for &channel in &channels[1..] {
        tab(&mut app);
        assert_eq!(focused(&app), Some(channel));
    }
    tab(&mut app);
    let forward = focused(&app);
    click_at(&mut app, first);
    shift_tab(&mut app);
    let backward = focused(&app);
    assert!(
        left_the_property(forward) && left_the_property(backward),
        "Tab landed on {forward:?} and Shift+Tab on {backward:?}, skipped {skipped:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_slider_drag_cancels_when_canvas_collapses_vertically() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let key = format!("property:{SOURCE}:factor");
    let start = slider_thumb_center(&app, entity, &key);
    let dragged = [start[0] + 120.0, start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, dragged, true);
    let original_height = {
        let mut editor_dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
        let frame = editor_dock.frames.get_mut(&0).unwrap();
        let leaf = frame
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == "graph")
            .unwrap();
        let original = leaf.h;
        leaf.h = 0.0;
        original
    };
    host_frame(&mut app);
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let canvas = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "graph-canvas").unwrap(),
        )
        .unwrap();
        assert!(canvas.width.get() > 0.0 && canvas.height.get() <= 0.0, "{canvas:?}");
    }
    app.world
        .resource_mut::<acacia_editor_ui::dock::EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == "graph")
        .unwrap()
        .h = original_height;
    host_frame(&mut app);
    run_until_idle(&mut app);
    pointer_frame(&mut app, dragged, false);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_point_plane_scales_vertical_point_position_by_plane_height() {
    use acacia_graph::{
        DynamicPortPolicy, GraphCapabilities, GraphListValue, GraphMapValue, GraphPointSurface, GraphSchema,
        GraphValue, NodeCapabilities, NodeKindDescriptor, PropertyDescriptor, descriptor,
    };
    let schema = GraphSchema {
        domain: descriptor("acacia.test").unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        templates: Vec::new(),
        settings: Vec::new(),
        variable_types: Vec::new(),
        nodes: vec![NodeKindDescriptor {
            reference: descriptor("acacia.test.node.source").unwrap(),
            version: 1,
            title: "Source".to_string(),
            category: "Test".to_string(),
            icon: None,
            search_terms: Vec::new(),
            documentation: None,
            ports: Vec::new(),
            properties: vec![
                PropertyDescriptor {
                    reference: descriptor("acacia.test.samples").unwrap(),
                    display_name: "Samples".to_string(),
                    value_type: descriptor("acacia.test.list").unwrap(),
                    default_value: None,
                    required: false,
                    choices: Vec::new(),
                    blank: None,
                    element: None,
                    choice_source: None,
                },
                PropertyDescriptor {
                    reference: descriptor("acacia.test.x_range").unwrap(),
                    display_name: "X".to_string(),
                    value_type: descriptor("acacia.test.range").unwrap(),
                    default_value: Some(GraphValue::Vec2([0.0, 1.0])),
                    required: false,
                    choices: Vec::new(),
                    blank: None,
                    element: None,
                    choice_source: None,
                },
                PropertyDescriptor {
                    reference: descriptor("acacia.test.y_range").unwrap(),
                    display_name: "Y".to_string(),
                    value_type: descriptor("acacia.test.range").unwrap(),
                    default_value: Some(GraphValue::Vec2([0.0, 1.0])),
                    required: false,
                    choices: Vec::new(),
                    blank: None,
                    element: None,
                    choice_source: None,
                },
            ],
            capabilities: NodeCapabilities::SELECTABLE,
            dynamic_ports: DynamicPortPolicy::None,
            semantic_parents: Vec::new(),
            view_key: None,
            instance_kind: None,
            ordered_children: false,
        }],
        point_surfaces: vec![GraphPointSurface {
            node_kind: descriptor("acacia.test.node.source").unwrap(),
            list: descriptor("acacia.test.samples").unwrap(),
            position: "at".to_string(),
            label: None,
            x_range: descriptor("acacia.test.x_range").unwrap(),
            y_range: Some(descriptor("acacia.test.y_range").unwrap()),
        }],
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
    };
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let sample = GraphValue::List(GraphListValue {
        element_type: descriptor("acacia.test.sample").unwrap(),
        values: vec![GraphValue::Map(GraphMapValue {
            value_type: descriptor("acacia.test.sample").unwrap(),
            values: [("at".to_string(), GraphValue::Vec2([0.25, 0.25]))]
                .into_iter()
                .collect(),
        })],
    });
    let node_id: acacia_graph::NodeId = SOURCE.parse().unwrap();
    thread
        .handle()
        .command(|session| session.graphs_mut().replace_graph_schemas(vec![schema], None))
        .unwrap();
    thread
        .handle()
        .command(move |session| {
            session
                .graphs_mut()
                .set_graph_node_property(node_id, "acacia.test.samples".parse().unwrap(), Some(sample))
                .0
        })
        .unwrap();
    thread
        .handle()
        .command(move |session| {
            session
                .graphs_mut()
                .select_graph_elements(vec![acacia_graph::GraphElementId::Node(node_id)], false)
        })
        .unwrap();
    run_until_idle(&mut app);
    let plane_el = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "graph-point-plane")
            .unwrap()
    };
    let plane_rect = rect(&app, entity, plane_el);
    let point_el = item(&app, entity, "graph-plane-points", "0", "graph-plane-point");
    let point_rect = rect(&app, entity, point_el);
    assert!(
        point_rect[1] > plane_rect[1] + plane_rect[3] * 0.5,
        "point_rect={point_rect:?}, plane_rect={plane_rect:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_minimap_avoids_default_column_nodes_and_fits_its_own_box() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    assert!(
        thread
            .handle()
            .command(|session| session.graphs_mut().move_graph_node(SOURCE, 0.0, 150.0).0)
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    let element_id = |name: &str| {
        let store = app.world.resource::<UIDocumentStore>();
        store.get(entity).unwrap().element_handle(&app.world, name).unwrap()
    };
    let minimap = rect(&app, entity, element_id("graph-minimap"));
    assert_eq!([minimap[2], minimap[3]], [96.0, 64.0], "{minimap:?}");
    let node = rect(
        &app,
        entity,
        item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node"),
    );
    let separated_horizontally = node[0] + node[2] <= minimap[0] || minimap[0] + minimap[2] <= node[0];
    let separated_vertically = node[1] + node[3] <= minimap[1] || minimap[1] + minimap[3] <= node[1];
    assert!(
        separated_horizontally || separated_vertically,
        "minimap {minimap:?} overlaps default-column node {node:?}"
    );
    let viewport = rect(&app, entity, element_id("graph-minimap-viewport"));
    let blip = rect(
        &app,
        entity,
        item(&app, entity, "graph-minimap-nodes", SOURCE, "graph-minimap-node"),
    );
    for inner in [viewport, blip] {
        assert!(
            inner[0] >= minimap[0]
                && inner[1] >= minimap[1]
                && inner[0] + inner[2] <= minimap[0] + minimap[2]
                && inner[1] + inner[3] <= minimap[1] + minimap[3],
            "{inner:?} escapes minimap {minimap:?}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
