use std::collections::BTreeMap;

use acacia_graph_editor::live::{GraphEdgeLiveState, GraphLiveStatus, GraphNodeLiveState, STALE_GRAPH_MESSAGE};
use acacia_graph_editor::session::GraphEditing;
use uuid::Uuid;

use super::*;
use crate::host::live::{AUTHORED_REVISION, MockPlayBackend, live_session, record_for};

fn live_panel_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    MockPlayBackend,
    acacia_core::AssetId,
    acacia_graph::NodeId,
    acacia_graph::EdgeId,
    Uuid,
    Uuid,
) {
    let (temp, mut session, backend, node_id, edge_id) = live_session();
    let asset = session.graphs().graph_snapshot().unwrap().asset_id;
    assert!(session.create_node().is_success());
    assert!(session.create_node().is_success());
    assert!(session.graphs_mut().open_graph_asset(&asset.to_string()).is_success());
    session.graphs_mut().set_graph_viewport([-200.0, -200.0], 1.0);
    let mut entities: Vec<Uuid> = session
        .snapshot()
        .nodes
        .iter()
        .filter_map(|node| node.id.parse::<Uuid>().ok())
        .collect();
    entities.sort();
    assert!(entities.len() >= 2);
    let first = entities[0];
    let second = entities[1];

    let (mut app, thread, entity) = service_fixture_with(session);
    let play_backend = backend.clone();
    thread
        .handle()
        .with_session(move |session| session.install_play_backend(play_backend).unwrap())
        .unwrap();
    asset_preview::show(&mut app, "viewport", "graph");
    run_until_idle(&mut app);
    (
        temp, app, thread, entity, backend, asset, node_id, edge_id, first, second,
    )
}

fn element_visible(app: &App, entity: acacia_core::Entity, id: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let handle = document.element_handle(&app.world, id).unwrap();
    !acacia_ui_mount::presentation_hidden(&app.world, document, handle).unwrap()
}

fn element_text(app: &App, entity: acacia_core::Entity, id: &str) -> String {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let handle = document.element_handle(&app.world, id).unwrap();
    acacia_ui_mount::presentation_text(&app.world, document, handle).unwrap()
}

fn element_classes(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) -> Vec<String> {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document.resolve(&app.world, element).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    views.tree(document).classes(node).to_vec()
}

fn row_number(app: &App, entity: acacia_core::Entity, group: &str, key: &str, field: &str) -> f64 {
    let rows = activity::rows(app, entity, group);
    let row = rows
        .iter()
        .find(|row| row.key == acacia_ui_mount::UISelectionKey::Text(key.into()))
        .unwrap_or_else(|| panic!("{group} has no row {key}"));
    row.field(acacia_ui_api::UICollectionFieldId::from_name(field))
        .and_then(|value| value.as_number())
        .unwrap_or_else(|| panic!("{group} row {key} field {field} is not a number"))
}

fn element_center(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) -> [f32; 2] {
    let [x, y, width, height] = rect(app, entity, element);
    [x + width / 2.0, y + height / 2.0]
}

#[test]
fn graph_panel_shows_live_node_edge_overlay_and_target_picker_during_play() {
    let (_temp, mut app, thread, entity, backend, asset, node_id, edge_id, first, second) = live_panel_fixture();
    let node_key = format!("node:{node_id}");
    let edge_key = edge_id.to_string();

    assert!(!element_visible(&app, entity, "graph-debug-target"));
    assert!(!element_visible(&app, entity, "graph-live-stale"));
    assert_eq!(backend.0.lock().unwrap().captures, 0);

    {
        let mut state = backend.0.lock().unwrap();
        state.frame = 3;
        state.records = vec![
            record_for(
                first,
                asset,
                AUTHORED_REVISION,
                BTreeMap::from([(
                    node_id,
                    GraphNodeLiveState {
                        status: GraphLiveStatus::Active,
                        progress: Some(0.35),
                        value: Some("0.35".to_owned()),
                        diagnostic: Some("warn: clip".to_owned()),
                    },
                )]),
                BTreeMap::from([(
                    edge_id,
                    GraphEdgeLiveState {
                        active: true,
                        progress: Some(0.6),
                    },
                )]),
            ),
            record_for(
                second,
                asset,
                AUTHORED_REVISION,
                BTreeMap::from([(
                    node_id,
                    GraphNodeLiveState {
                        status: GraphLiveStatus::Failed,
                        progress: None,
                        value: Some("blocked".to_owned()),
                        diagnostic: Some("missing target".to_owned()),
                    },
                )]),
                BTreeMap::new(),
            ),
        ];
    }

    thread
        .handle()
        .command(|session| {
            let result = session.enter_play_mode().unwrap();
            let _ = session.clear_selection();
            result
        })
        .unwrap();
    run_until_idle(&mut app);

    assert_eq!(backend.0.lock().unwrap().captures, 1);
    assert!(element_visible(&app, entity, "graph-debug-target"));
    assert!(!element_visible(&app, entity, "graph-live-stale"));

    let node_el = item(&app, entity, "graph-items", &node_key, "graph-item");
    let node_classes = element_classes(&app, entity, node_el);
    assert!(
        node_classes.iter().any(|class| class == "live-active"),
        "{node_classes:?}"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-items", &node_key, "live-value"),
        "0.35"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-items", &node_key, "live-diagnostic"),
        "warn: clip"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-wires", &edge_key, "class"),
        "live-active"
    );
    assert!((row_number(&app, entity, "graph-wires", &edge_key, "live-progress") - 0.6).abs() < 1e-5);

    thread
        .handle()
        .command(|session| session.step_play_mode(1).unwrap())
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(backend.0.lock().unwrap().captures, 2);

    let button = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "graph-debug-target")
            .unwrap()
    };
    let button_point = element_center(&app, entity, button);
    click_at(&mut app, button_point);
    assert_eq!(backend.0.lock().unwrap().captures, 2);

    let second_key = second.to_string();
    let option = item(
        &app,
        entity,
        "graph-debug-target-popup",
        &second_key,
        "graph-debug-target-option",
    );
    let option_point = element_center(&app, entity, option);
    click_at(&mut app, option_point);
    assert_eq!(backend.0.lock().unwrap().captures, 3);

    let node_classes = element_classes(&app, entity, node_el);
    assert!(
        node_classes.iter().any(|class| class == "live-failed"),
        "{node_classes:?}"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-items", &node_key, "live-value"),
        "blocked"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-items", &node_key, "live-diagnostic"),
        "missing target"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-wires", &edge_key, "class"),
        ""
    );

    let button_point = element_center(&app, entity, button);
    click_at(&mut app, button_point);
    let auto_option = item(
        &app,
        entity,
        "graph-debug-target-popup",
        "auto",
        "graph-debug-target-option",
    );
    let auto_point = element_center(&app, entity, auto_option);
    click_at(&mut app, auto_point);
    let node_classes = element_classes(&app, entity, node_el);
    assert!(
        node_classes.iter().any(|class| class == "live-active"),
        "{node_classes:?}"
    );

    let captures_before_hide = backend.0.lock().unwrap().captures;
    asset_preview::show(&mut app, "graph", "viewport");
    thread
        .handle()
        .command(|session| session.step_play_mode(1).unwrap())
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(backend.0.lock().unwrap().captures, captures_before_hide);

    asset_preview::show(&mut app, "viewport", "graph");
    assert_eq!(backend.0.lock().unwrap().captures, captures_before_hide + 1);
    assert!(element_visible(&app, entity, "graph-debug-target"));

    let captures_before_exit = backend.0.lock().unwrap().captures;
    thread
        .handle()
        .command(|session| session.exit_play_mode().unwrap())
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(backend.0.lock().unwrap().captures, captures_before_exit);
    assert!(!element_visible(&app, entity, "graph-debug-target"));
    let node_classes = element_classes(&app, entity, node_el);
    assert!(
        !node_classes.iter().any(|class| class.starts_with("live-")),
        "{node_classes:?}"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-wires", &edge_key, "class"),
        ""
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_panel_dims_surface_and_shows_stale_banner_on_revision_mismatch() {
    let (_temp, mut app, thread, entity, backend, asset, node_id, edge_id, first, _) = live_panel_fixture();
    let node_key = format!("node:{node_id}");
    let edge_key = edge_id.to_string();

    {
        let mut state = backend.0.lock().unwrap();
        state.frame = 11;
        state.records = vec![record_for(
            first,
            asset,
            AUTHORED_REVISION + 1,
            BTreeMap::from([(
                node_id,
                GraphNodeLiveState {
                    status: GraphLiveStatus::Active,
                    progress: Some(0.5),
                    value: None,
                    diagnostic: None,
                },
            )]),
            BTreeMap::from([(
                edge_id,
                GraphEdgeLiveState {
                    active: true,
                    progress: Some(0.5),
                },
            )]),
        )];
    }

    thread
        .handle()
        .command(|session| session.enter_play_mode().unwrap())
        .unwrap();
    run_until_idle(&mut app);

    assert!(element_visible(&app, entity, "graph-live-stale"));
    assert_eq!(element_text(&app, entity, "graph-live-stale"), STALE_GRAPH_MESSAGE);

    let surface = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "graph-surface")
            .unwrap()
    };
    let surface_classes = element_classes(&app, entity, surface);
    assert!(
        surface_classes.iter().any(|class| class == "live-stale"),
        "{surface_classes:?}"
    );
    let node_el = item(&app, entity, "graph-items", &node_key, "graph-item");
    let node_classes = element_classes(&app, entity, node_el);
    assert!(
        node_classes.iter().any(|class| class == "live-stale"),
        "{node_classes:?}"
    );
    assert_eq!(
        menu_items::row_text(&app, entity, "graph-wires", &edge_key, "class"),
        "live-active live-stale"
    );

    thread
        .handle()
        .command(|session| session.exit_play_mode().unwrap())
        .unwrap();
    run_until_idle(&mut app);
    assert!(!element_visible(&app, entity, "graph-live-stale"));
    let surface_classes = element_classes(&app, entity, surface);
    assert!(
        !surface_classes.iter().any(|class| class == "live-stale"),
        "{surface_classes:?}"
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
