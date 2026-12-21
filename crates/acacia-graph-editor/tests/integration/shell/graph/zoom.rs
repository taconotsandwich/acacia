//! Graph content that keeps Slint's screen metrics while the canvas zooms.

use super::*;
use acacia_graph_editor::session::GraphEditing;

const OUTPUT: &str = "33333333-3333-4333-8333-333333333333";
const INPUT: &str = "55555555-5555-4555-8555-555555555555";

/// `node.slint` lays a port's label out in screen pixels beside the zoomed
/// port cell: 98 x 18, 14 px right of an input or 102 px left of an output,
/// 4 px up, in the 10 px caption font at every zoom.
#[test]
fn graph_port_labels_keep_their_screen_size_at_any_zoom() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([0.0, 0.0], 2.0))
        .unwrap();
    run_until_idle(&mut app);
    for (id, left) in [(INPUT, 14.0), (OUTPUT, -102.0)] {
        let key = format!("port:{id}");
        let cell = rect(&app, entity, item(&app, entity, "graph-items", &key, "graph-item"));
        let label = item(&app, entity, "graph-items", &key, "graph-port-label");
        let expected = [cell[0] + left, cell[1] - 4.0, 98.0, 18.0];
        let actual = rect(&app, entity, label);
        assert!(
            actual.iter().zip(expected).all(|(a, e)| (a - e).abs() < 0.01),
            "{id}: {actual:?} != {expected:?}"
        );
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let font = document
            .style(&app.world, document.resolve(&app.world, label).unwrap())
            .font_size;
        assert_eq!(font * 2.0, 10.0, "{id}");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `FlatSlider` zooms only its box on a graph node: the 12 px knob, the
/// 4 px groove and its 6 px inset stay screen pixels at every zoom.
#[test]
fn graph_sliders_keep_their_screen_metrics_at_any_zoom() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([0.0, 0.0], 2.0))
        .unwrap();
    run_until_idle(&mut app);
    let key = format!("property:{SOURCE}:factor");
    let slider = item(&app, entity, "graph-items", &key, "graph-property-slider");
    let host = rect(
        &app,
        entity,
        item(&app, entity, "graph-items", &key, "graph-property-slider-host"),
    );
    let travel = host[2] - 12.0;
    assert!((host[3] - 44.0).abs() < 0.01, "{host:?}");
    let groove = acacia_core::Rect {
        x: host[0] + 6.0,
        y: host[1],
        width: travel,
        height: host[3],
    };
    let fill = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document.resolve(&app.world, slider).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        acacia_ui_mount::systems::controls::control_part_boxes(views.tree(document), node, &groove, &groove, 1.0)
            .into_iter()
            .next()
            .unwrap()
            .layout
    };
    let thumb_side = (host[3] * 2.0).max(12.0);
    let thumb_travel = (host[2] - thumb_side).max(0.0);
    for (local, actual, expected) in [
        (
            "slider thumb",
            slider_thumb(&app, entity, &key),
            [
                host[0] + thumb_travel / 2.0,
                host[1] + (host[3] - thumb_side) * 0.5,
                thumb_side,
                thumb_side,
            ],
        ),
        (
            "slider fill",
            [fill.x, fill.y, fill.width, fill.height],
            [host[0] + 6.0, host[1], travel / 2.0, host[3]],
        ),
    ] {
        assert!(
            actual.iter().zip(expected).all(|(a, e)| (a - e).abs() < 0.01),
            "{local}: {actual:?} != {expected:?}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// `node.slint` strokes a node's edge, its header rule and its property
/// rules in screen pixels over the zoomed body: at 2x each is half a
/// surface pixel, a selected edge one, and the header still covers the
/// edge it sits on.
#[test]
fn graph_node_rules_keep_their_screen_width_at_any_zoom() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([0.0, 0.0], 2.0))
        .unwrap();
    run_until_idle(&mut app);
    let node = format!("node:{SOURCE}");
    let body = item(&app, entity, "graph-items", &node, "graph-node");
    let header = item(&app, entity, "graph-items", &node, "graph-node-header");
    let property = format!("property:{SOURCE}:factor");
    let rule = item(&app, entity, "graph-items", &property, "graph-property");
    let rules = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let style = |element| document.style(&app.world, document.resolve(&app.world, element).unwrap());
        format!(
            "{:?} {:?} {:?} {:?} {:?}",
            style(body).border_width.left,
            style(body).border_radius.top_left,
            style(header).border_width.bottom,
            style(header).padding.top,
            style(rule).border_width.bottom
        )
    };
    let covers = |app: &App| {
        let [x, y, width, _] = rect(app, entity, body);
        let top = rect(app, entity, header);
        assert!(
            top.iter().zip([x, y, width, 56.0]).all(|(a, e)| (a - e).abs() < 0.01),
            "{top:?}"
        );
    };
    assert_eq!(rules(&app), "Px(0.5) Px(3.0) Px(0.5) Px(0.5) Px(0.5)");
    covers(&app);
    thread
        .handle()
        .command(|session| session.graphs_mut().select_graph_element_by_id("node", SOURCE, false))
        .unwrap();
    run_until_idle(&mut app);
    assert!(rules(&app).starts_with("Px(1.0) "), "{}", rules(&app));
    covers(&app);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
