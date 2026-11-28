//! The Animation Graph domain's own schema and validation, installed as its editor
//! plugin installs them, authored through the graph panel: what the document holds
//! beside the canvas, the plane a blend space places samples on, and every node kind.

use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema,
};
use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_graph::{
    ConnectionDecision, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId,
    GraphNode, GraphSchemaProvider, GraphSourceDocument, GraphValue, NodeId, PortId, VariableId,
};
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::session::schemas::GraphConnectionProposal;
use acacia_graph_editor::session::schemas::GraphSchemaHooks;
use acacia_ui_mount::UiDocumentStore;

use crate::editor_driver::{run_until_idle, wait};

// The Graph and Animation panels, which register with the shell from their
// package editors.
extern crate acacia_animation3d_editor;
extern crate acacia_graph_editor;

pub(crate) mod support;
use support::*;

mod ik;
mod kinds;
mod layers;
mod preview;

/// What the plugin answers the host with.
#[derive(Debug)]
pub(crate) struct AnimationHooks;

impl GraphSchemaHooks for AnimationHooks {
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, String> {
        let schema = AnimationGraphSchema::new();
        Ok(proposals
            .iter()
            .map(|proposal| schema.connection_policy(graph, proposal.output, proposal.input))
            .collect())
    }

    fn validate(
        &self,
        _domain: &str,
        graph: &GraphDocument,
    ) -> Result<Vec<GraphDiagnostic>, String> {
        let mut out = GraphDiagnostics::new();
        AnimationGraphSchema::new().validate(graph, &mut out);
        Ok(out.as_slice().to_vec())
    }
}

/// A project that opened a graph from the template the domain's menu offers.
fn fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    fixture_packages(&["acacia-graph", "acacia-animation3d"])
}

fn fixture_packages(
    packages: &[&str],
) -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    let schema = AnimationGraphSchema::new().schema();
    let template = schema
        .templates
        .iter()
        .find(|template| template.reference.key.as_str() == Keys::TEMPLATE_REST_POSE)
        .unwrap();
    let source = GraphSourceDocument::from_graph(template.instantiate("example")).unwrap();
    let (temp, mut app, thread, entity, path) =
        project_fixture_packages(source.source_bytes(), packages);
    thread
        .handle()
        .with_session(|session| {
            session
                .graphs_mut()
                .replace_graph_schemas(vec![schema], Some(Box::new(AnimationHooks)))
        })
        .unwrap();
    run_until_idle(&mut app);
    (temp, app, thread, entity, path)
}

fn document(thread: &SessionThread) -> GraphDocument {
    thread
        .handle()
        .with_session(|session| session.graphs().graph_snapshot().unwrap().document)
        .unwrap()
}

/// A new node of `kind`, under the template's and selected as a press selects it.
fn created(app: &mut App, thread: &SessionThread, kind: &str) -> GraphNode {
    let kind = kind.to_string();
    let id = thread
        .handle()
        .with_session(move |session| {
            let (result, outcome) = session.graphs_mut().create_graph_node(&kind, 0.0, 150.0);
            assert!(result.is_success(), "{}", result.message);
            let id = outcome
                .unwrap()
                .created
                .into_iter()
                .find_map(|element| match element {
                    GraphElementId::Node(id) => Some(id),
                    _ => None,
                })
                .unwrap();
            session
                .graphs_mut()
                .select_graph_element(Some(GraphElementId::Node(id)), false);
            id
        })
        .unwrap();
    run_until_idle(app);
    document(thread).node(id).unwrap().clone()
}

fn property_key(owner: impl std::fmt::Display, property: &str) -> String {
    format!("property:{owner}:{property}")
}

fn element(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    store.get(entity).unwrap().element_handle(id).unwrap()
}

fn text_of(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) -> String {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_text(store.get(entity).unwrap(), element).unwrap()
}

fn has_item(
    app: &App,
    entity: acacia_core::Entity,
    collection: &str,
    key: &str,
    local: &str,
) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle(collection).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .is_some()
}

/// Type `text` into a field and press Enter, as an author commits it.
fn commit_text(app: &mut App, at: [f32; 2], text: &str) {
    type_at(app, at, text);
    viewport::keys(app, &[("Enter", true), ("Enter", false)]);
}

fn held_value(thread: &SessionThread, node: NodeId, property: &str) -> Option<GraphValue> {
    document(thread)
        .node(node)
        .unwrap()
        .properties
        .iter()
        .find(|(key, _)| key.as_str() == property)
        .map(|(_, value)| value.clone())
}

fn samples(thread: &SessionThread, node: NodeId) -> Vec<GraphValue> {
    match held_value(thread, node, Keys::PROPERTY_ENTRIES) {
        Some(GraphValue::List(list)) => list.values,
        None => Vec::new(),
        held => panic!("{held:?}"),
    }
}

fn sample_position(sample: &GraphValue) -> GraphValue {
    match sample {
        GraphValue::Map(map) => map.values["position"].clone(),
        held => panic!("{held:?}"),
    }
}

fn assert_near(actual: [f64; 2], expected: [f64; 2]) {
    let close = actual
        .iter()
        .zip(expected)
        .all(|(actual, expected)| (actual - expected).abs() < 0.03);
    assert!(close, "{actual:?} is not near {expected:?}");
}

fn vec2(value: &GraphValue) -> [f64; 2] {
    match value {
        GraphValue::Vec2(value) => *value,
        held => panic!("{held:?}"),
    }
}

/// Where a position on the plane stands in the window, each axis `0..=1`, y up.
fn on_plane(app: &App, entity: acacia_core::Entity, x: f32, y: f32) -> [f32; 2] {
    let plane = rect(app, entity, element(app, entity, "graph-point-plane"));
    [plane[0] + plane[2] * x, plane[1] + plane[3] * (1.0 - y)]
}

fn point_center(app: &App, entity: acacia_core::Entity, index: usize) -> [f32; 2] {
    center(
        app,
        entity,
        item(
            app,
            entity,
            "graph-plane-points",
            &index.to_string(),
            "graph-plane-point",
        ),
    )
}

fn plane_fraction(app: &App, entity: acacia_core::Entity, at: [f32; 2]) -> [f64; 2] {
    let plane = rect(app, entity, element(app, entity, "graph-point-plane"));
    [
        f64::from((at[0] - plane[0]) / plane[2]),
        f64::from(1.0 - (at[1] - plane[1]) / plane[3]),
    ]
}

#[test]
fn a_graph_authors_its_settings_and_variables_beside_its_canvas() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let graph = document(&thread);
    let side = rect(&app, entity, element(&app, entity, "graph-side"));
    let canvas = rect(&app, entity, element(&app, entity, "graph-canvas"));
    assert!(
        side[2] > 0.0 && side[0] >= canvas[0] + canvas[2] - 0.5,
        "{side:?} {canvas:?}"
    );
    let skeleton = item(
        &app,
        entity,
        "graph-settings",
        &property_key(graph.id, Keys::PROPERTY_SKELETON),
        "graph-property-reference",
    );
    assert_eq!(text_of(&app, entity, skeleton), "None");
    assert!(graph.variables.is_empty());

    let add = |app: &App, data_type: &str| {
        center(
            app,
            entity,
            item(
                app,
                entity,
                "graph-variable-types",
                data_type,
                "graph-variable-add",
            ),
        )
    };
    let at = add(&app, Keys::TYPE_FLOAT);
    click_at(&mut app, at);
    let at = add(&app, Keys::TYPE_TRIGGER);
    click_at(&mut app, at);
    let held = document(&thread).variables;
    assert_eq!(held.len(), 2);
    assert_eq!(
        [held[0].name.as_str(), held[1].name.as_str()],
        ["Float", "Trigger"]
    );
    assert_eq!(held[0].default_value, Some(GraphValue::F64(0.0)));
    assert_eq!(held[1].default_value, None);
    let (float, trigger) = (held[0].id, held[1].id);
    assert!(
        !has_item(
            &app,
            entity,
            "graph-variables",
            &property_key(trigger, "default"),
            "graph-property-value"
        ),
        "a trigger holds no default"
    );

    let on_disk = std::fs::read(&source).unwrap();
    let field = |app: &App, property: &str| {
        center(
            app,
            entity,
            item(
                app,
                entity,
                "graph-variables",
                &property_key(float, property),
                "graph-property-value",
            ),
        )
    };
    let at = field(&app, "name");
    commit_text(&mut app, at, "Speed");
    assert_eq!(document(&thread).variables[0].name, "Speed");
    assert_ne!(std::fs::read(&source).unwrap(), on_disk);
    let at = field(&app, "default");
    commit_text(&mut app, at, "0.75");
    assert_eq!(
        document(&thread).variables[0].default_value,
        Some(GraphValue::F64(0.75))
    );
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(
        document(&thread).variables[0].default_value,
        Some(GraphValue::F64(0.0))
    );

    let remove = center(
        &app,
        entity,
        item(
            &app,
            entity,
            "graph-variables",
            &property_key(trigger, "name"),
            "graph-variable-remove",
        ),
    );
    click_at(&mut app, remove);
    assert_eq!(document(&thread).variables.len(), 1);
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(document(&thread).variables.len(), 2);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_two_dimensional_blend_space_places_and_drags_samples_on_its_plane() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    let node = created(&mut app, &thread, Keys::NODE_BLEND_SPACE_2D).id;
    assert!(rect(&app, entity, element(&app, entity, "graph-point-plane"))[2] > 0.0);

    let at = on_plane(&app, entity, 0.25, 0.75);
    click_at(&mut app, at);
    let held = samples(&thread, node);
    assert_eq!(held.len(), 1, "a press adds one sample");
    assert_near(vec2(&sample_position(&held[0])), [0.25, 0.75]);
    let point = point_center(&app, entity, 0);
    assert_near(plane_fraction(&app, entity, point), [0.25, 0.75]);
    undo(&thread);
    run_until_idle(&mut app);
    assert!(samples(&thread, node).is_empty(), "the press was one edit");

    let at = on_plane(&app, entity, 0.25, 0.75);
    click_at(&mut app, at);
    let placed = samples(&thread, node);

    // A press on a point adds nothing, a drag shows where it would land and
    // commits only on release, as one edit.
    let start = point_center(&app, entity, 0);
    let end = on_plane(&app, entity, 0.5, 0.5);
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert_eq!(samples(&thread, node), placed, "a drag commits nothing");
    let shown = point_center(&app, entity, 0);
    assert_near(plane_fraction(&app, entity, shown), [0.5, 0.5]);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    let moved = samples(&thread, node);
    assert_eq!(moved.len(), 1);
    assert_near(vec2(&sample_position(&moved[0])), [0.5, 0.5]);
    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(samples(&thread, node), placed, "the drag was one edit");

    // Escape drops a drag, and the release after it commits nothing.
    let start = point_center(&app, entity, 0);
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    let shown = point_center(&app, entity, 0);
    assert_near(plane_fraction(&app, entity, shown), [0.25, 0.75]);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_eq!(samples(&thread, node), placed);

    // A press that stays put moves nothing.
    let start = point_center(&app, entity, 0);
    click_at(&mut app, start);
    assert_eq!(samples(&thread, node), placed);

    // The ranges beside the plane are the node's own fields, and rescale it.
    let range = center(
        &app,
        entity,
        item(
            &app,
            entity,
            "graph-plane-ranges",
            &property_key(node, Keys::PROPERTY_RANGE_X),
            "graph-property-1",
        ),
    );
    commit_text(&mut app, range, "0.5");
    assert_eq!(
        held_value(&thread, node, Keys::PROPERTY_RANGE_X),
        Some(GraphValue::Vec2([0.0, 0.5]))
    );
    let shown = point_center(&app, entity, 0);
    assert_near(plane_fraction(&app, entity, shown), [0.5, 0.75]);

    // Nothing is shown for a node that places nothing.
    thread
        .handle()
        .with_session(|session| session.graphs_mut().select_graph_element(None, false))
        .unwrap();
    run_until_idle(&mut app);
    assert!(!has_item(
        &app,
        entity,
        "graph-plane-points",
        "0",
        "graph-plane-point"
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_one_dimensional_blend_space_places_samples_on_a_line() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    let node = created(&mut app, &thread, Keys::NODE_BLEND_SPACE_1D).id;
    assert!(
        !has_item(
            &app,
            entity,
            "graph-plane-ranges",
            &property_key(node, Keys::PROPERTY_RANGE_Y),
            "graph-property-1"
        ),
        "a line has one range"
    );
    let at = on_plane(&app, entity, 0.75, 0.9);
    click_at(&mut app, at);
    let held = samples(&thread, node);
    assert_eq!(held.len(), 1);
    match sample_position(&held[0]) {
        GraphValue::F64(x) => assert!((x - 0.75).abs() < 0.03, "{x}"),
        position => panic!("{position:?}"),
    }
    let point = point_center(&app, entity, 0);
    let fraction = plane_fraction(&app, entity, point);
    assert!((fraction[0] - 0.75).abs() < 0.03, "{fraction:?}");
    assert!((fraction[1] - 0.5).abs() < 0.03, "{fraction:?}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
