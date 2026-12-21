use crate::session::GraphEditing;
use acacia_core::AssetId;
use acacia_graph::{
    DynamicPortPolicy, GraphAssetValue, GraphCapabilities, GraphListValue, GraphSchema, GraphValue, NodeCapabilities,
    NodeKindDescriptor, PropertyDescriptor,
};

use super::*;
use acacia_editor::state::ComponentArrayOp;

const LIST: &str = "test.editor.items";
const EMPTY: &str = "test.editor.empty";
const POINTS: &str = "test.editor.points";
const REFERENCE: &str = "test.editor.reference";
const SCALAR: &str = "test.editor.scalar";
const UNSET: &str = "test.editor.unset";

struct ListFixture {
    _temp: tempfile::TempDir,
    service: EditorSession,
    source_file: PathBuf,
    node: String,
    original_bytes: Vec<u8>,
}

fn list(values: Vec<GraphValue>) -> GraphValue {
    GraphValue::List(GraphListValue {
        element_type: descriptor("test.editor.type").unwrap(),
        values,
    })
}

fn numbers(values: &[f64]) -> GraphValue {
    list(values.iter().copied().map(GraphValue::F64).collect())
}

/// A node with a three-element list, an empty list, a list of multi-component
/// elements, an asset reference and a scalar. The source carries a comment no
/// canonical write would produce, so an exact restore is observable.
fn list_fixture(schemas: Vec<GraphSchema>) -> ListFixture {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    if !schemas.is_empty() {
        service.graphs_mut().replace_graph_schemas(schemas, None);
    }
    let source_file = project_dir.join("assets/graphs/lists.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let id = NodeId::new();
    let mut node = GraphNode {
        id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [12.0, 24.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    for (key, value) in [
        (LIST, numbers(&[1.0, 2.0, 3.0])),
        (EMPTY, list(Vec::new())),
        (POINTS, list(vec![GraphValue::Vec2([1.0, 2.0])])),
        (
            REFERENCE,
            GraphValue::Asset(GraphAssetValue {
                asset: AssetId::new(),
                expected: None,
            }),
        ),
        (SCALAR, GraphValue::F64(0.25)),
    ] {
        node.properties.insert(descriptor(key).unwrap().key, value);
    }
    let mut document = GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    let source = String::from_utf8(canonical.source_bytes().to_vec()).unwrap().replacen(
        "type = \"Graph\"\n",
        "type = \"Graph\"\n# editor session sentinel: preserve exactly\n",
        1,
    );
    std::fs::write(&source_file, source.as_bytes()).unwrap();
    let original_bytes = std::fs::read(&source_file).unwrap();

    assert!(service.refresh_assets().is_success());
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/lists.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(service.select_asset(&asset_id).is_success());

    ListFixture {
        _temp: temp,
        service,
        source_file,
        node: id.to_string(),
        original_bytes,
    }
}

impl ListFixture {
    fn value(&self, key: &str) -> GraphValue {
        let id = self.node.parse::<NodeId>().unwrap();
        self.service
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .node(id)
            .unwrap()
            .properties[&descriptor(key).unwrap().key]
            .clone()
    }

    fn edit(&mut self, key: &str, op: ComponentArrayOp) -> EditorCommandResult {
        self.service.graphs_mut().edit_graph_node_list(&self.node, key, op).0
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.source_file).unwrap()
    }
}

#[test]
fn each_list_edit_changes_the_order_and_undoes_as_one_step() {
    let edits: [(ComponentArrayOp, &[f64]); 3] = [
        (ComponentArrayOp::Move { from: 2, to: 0 }, &[3.0, 1.0, 2.0]),
        (ComponentArrayOp::Remove(1), &[1.0, 3.0]),
        (ComponentArrayOp::Insert, &[1.0, 2.0, 3.0, 3.0]),
    ];
    for (op, expected) in edits {
        let mut fixture = list_fixture(Vec::new());
        let result = fixture.edit(LIST, op);
        assert!(result.is_success(), "{}", result.message);
        assert_eq!(fixture.value(LIST), numbers(expected), "{op:?}");
        assert_ne!(fixture.bytes(), fixture.original_bytes);

        assert!(fixture.service.undo().is_success());
        assert_eq!(fixture.value(LIST), numbers(&[1.0, 2.0, 3.0]), "{op:?}");
        assert_eq!(fixture.bytes(), fixture.original_bytes, "{op:?}");
    }
}

#[test]
fn list_edits_out_of_range_or_off_a_list_change_nothing() {
    let mut fixture = list_fixture(Vec::new());
    for (key, op) in [
        (LIST, ComponentArrayOp::Remove(3)),
        (LIST, ComponentArrayOp::Move { from: 2, to: 3 }),
        (LIST, ComponentArrayOp::Move { from: 3, to: 0 }),
        (EMPTY, ComponentArrayOp::Insert),
        (SCALAR, ComponentArrayOp::Insert),
        ("test.editor.missing", ComponentArrayOp::Insert),
    ] {
        let result = fixture.edit(key, op);
        assert!(!result.is_success(), "{key} {op:?}");
        assert_eq!(fixture.bytes(), fixture.original_bytes, "{key} {op:?}");
    }
    let refused = fixture.edit(EMPTY, ComponentArrayOp::Insert);
    assert!(refused.message.contains("declares no element"), "{}", refused.message);
}

/// A schema whose node declares one list property with this default.
fn declared_list_schema(key: &str, default: GraphValue) -> GraphSchema {
    let mut node = NodeKindDescriptor {
        reference: descriptor("test.editor.node").unwrap(),
        version: 1,
        title: "Fixture".to_string(),
        category: "Fixture".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    };
    node.properties.push(PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: "List".to_string(),
        value_type: descriptor("test.editor.type").unwrap(),
        default_value: Some(default),
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    });
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor("test.editor.graph").unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![node],
        templates: Vec::new(),
    }
}

#[test]
fn an_empty_list_takes_its_first_element_from_the_schema_default() {
    let mut fixture = list_fixture(vec![declared_list_schema(EMPTY, numbers(&[7.0, 8.0]))]);

    let result = fixture.edit(EMPTY, ComponentArrayOp::Insert);
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(fixture.value(EMPTY), numbers(&[7.0]));
}

#[test]
fn a_list_the_node_does_not_hold_yet_edits_from_its_declared_default() {
    let mut fixture = list_fixture(vec![declared_list_schema(UNSET, numbers(&[7.0, 8.0]))]);

    let result = fixture.edit(UNSET, ComponentArrayOp::Remove(0));
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(fixture.value(UNSET), numbers(&[8.0]));
}

#[test]
fn a_list_element_commits_from_its_control_text_and_undoes_as_one_step() {
    let mut fixture = list_fixture(Vec::new());
    let node = fixture.node.clone();
    let (result, _) =
        fixture
            .service
            .graphs_mut()
            .set_graph_node_list_element_by_text(&node, LIST, 1, &[], None, "9.5");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(fixture.value(LIST), numbers(&[1.0, 9.5, 3.0]));
    assert!(fixture.service.undo().is_success());
    assert_eq!(fixture.bytes(), fixture.original_bytes);

    let (result, _) =
        fixture
            .service
            .graphs_mut()
            .set_graph_node_list_element_by_text(&node, POINTS, 0, &[], Some(1), "6");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(fixture.value(POINTS), list(vec![GraphValue::Vec2([1.0, 6.0])]));
    assert!(fixture.service.undo().is_success());
    assert_eq!(fixture.bytes(), fixture.original_bytes);

    let (result, _) =
        fixture
            .service
            .graphs_mut()
            .set_graph_node_list_element_by_text(&node, LIST, 3, &[], None, "9.5");
    assert!(!result.is_success());
    assert_eq!(fixture.bytes(), fixture.original_bytes);
}

#[test]
fn empty_text_clears_an_asset_reference_to_nil() {
    let mut fixture = list_fixture(Vec::new());
    let node = fixture.node.clone();
    let (result, _) = fixture
        .service
        .graphs_mut()
        .set_graph_node_property_by_text(&node, REFERENCE, "");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(
        fixture.value(REFERENCE),
        GraphValue::Asset(GraphAssetValue {
            asset: AssetId::NIL,
            expected: None,
        })
    );
    assert!(fixture.service.undo().is_success());
    assert_eq!(fixture.bytes(), fixture.original_bytes);
}
