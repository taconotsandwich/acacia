mod catalog;
mod claims;
mod compile;
mod regions;
mod schema;
mod source;

use acacia_binary::binary_value;
use acacia_binary::value::Value;
use acacia_core::AssetId;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompileError,
    GraphCompileOutput, GraphCompiler, GraphDiagnostic, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint,
    GraphId, GraphNode, GraphSchema, GraphSchemaProvider, GraphTargetProfile, GraphValue, NodeId,
};
use base64::Engine;

use super::keys::key_ref;
use super::{
    BEHAVIOR_GRAPH_ASSET_TYPE, BEHAVIOR_GRAPH_DOMAIN_VERSION, BEHAVIOR_TASK_MANIFEST_FILE, BehaviorGraphCompiler,
    BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema, BehaviorTaskCatalog, behavior_graph_domain,
};

const MANIFEST: &str = r#"{
  "tasks": [{
    "id": "game.strike", "fullName": "Game.Strike", "name": "Strike",
    "category": "Combat", "tooltip": "Swings",
    "fields": [
      {"name": "Active", "kind": "bool", "required": false, "default": true},
      {"name": "Count", "kind": "int", "required": false, "default": 3},
      {"name": "Graph", "kind": "assetRef",
       "assetType": "acacia.behavior.behaviorgraph", "required": true},
      {"name": "Label", "kind": "string", "required": true},
      {"name": "Mode", "kind": "choice", "enumType": "Game.Mode",
       "values": ["Fast", "Slow"], "required": false, "default": "Slow"},
      {"name": "Slot", "kind": "identifier", "identifierType": "Game.Slot",
       "required": false, "default": 0},
      {"name": "Speed", "kind": "float", "required": false, "default": 1.5}
    ]
  }],
  "leaves": [
    {"owner": "Game.Brain", "name": "IsGrounded", "kind": "condition",
     "signature": "bool IsGrounded()", "category": null, "tooltip": null},
    {"owner": "Game.Brain", "name": "Patrol", "kind": "task",
     "signature": "LayerStatus Patrol()", "category": "AI", "tooltip": "Walks"},
    {"owner": "Game.Brain", "name": "Shout", "kind": "action",
     "signature": "void Shout()", "category": null, "tooltip": null}
  ]
}"#;

const STRIKE: &str = "acacia.behavior.task.game.strike";

pub(crate) fn field(name: &str) -> String {
    format!("{}{name}", Keys::TASK_FIELD_PREFIX)
}

fn current_manifest(body: &str) -> String {
    let mut document: serde_json::Value = serde_json::from_str(body).expect("fixture is valid JSON");
    document["schemaVersion"] = super::BEHAVIOR_TASK_MANIFEST_SCHEMA.into();
    document.to_string()
}

pub(crate) fn load_current_manifest(body: &str) -> BehaviorTaskCatalog {
    load_manifest(&current_manifest(body))
}

fn load_manifest(text: &str) -> BehaviorTaskCatalog {
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join(BEHAVIOR_TASK_MANIFEST_FILE), text).expect("the manifest is written");
    BehaviorTaskCatalog::load(directory.path())
}

/// Builds a document from the schema's own kinds, as the editor's creation does.
pub(crate) struct Author {
    schema: GraphSchema,
    pub(crate) document: GraphDocument,
}

impl Author {
    fn new() -> Self {
        Self::with_catalog(load_current_manifest(MANIFEST))
    }

    pub(crate) fn with_catalog(catalog: BehaviorTaskCatalog) -> Self {
        Self {
            schema: BehaviorGraphSchema::new(catalog).schema(),
            document: GraphDocument::new(GraphId::new(), behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
        }
    }

    pub(crate) fn add(&mut self, key: &str, parent: Option<NodeId>) -> NodeId {
        let kind = self
            .schema
            .node_kind(&key_ref(key).key)
            .unwrap_or_else(|| panic!("the schema declares {key}"));
        let parent = parent.map(|id| self.document.node(id).expect("the parent exists"));
        let node = kind
            .instantiate([0.0, 0.0], parent)
            .unwrap_or_else(|error| panic!("{key} stands here: {error:?}"));
        let id = node.id;
        self.document.nodes.push(node);
        id
    }

    pub(crate) fn root(&mut self) -> NodeId {
        self.add(Keys::NODE_ROOT, None)
    }

    pub(crate) fn named(&mut self, key: &str, parent: NodeId, name: &str) -> NodeId {
        let node = self.add(key, Some(parent));
        self.set(node, Keys::PROPERTY_NAME, text(name));
        node
    }

    pub(crate) fn initial_state(&mut self, fsm: NodeId, name: &str) -> NodeId {
        let state = self.named(Keys::NODE_STATE, fsm, name);
        self.set(state, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
        state
    }

    pub(crate) fn leaf(&mut self, key: &str, parent: NodeId, leaf: &str) -> NodeId {
        let node = self.add(key, Some(parent));
        self.set(node, Keys::PROPERTY_LEAF, text(leaf));
        node
    }

    pub(crate) fn node_mut(&mut self, node: NodeId) -> &mut GraphNode {
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .expect("the node exists")
    }

    pub(crate) fn set(&mut self, node: NodeId, key: &str, value: GraphValue) {
        self.node_mut(node).properties.insert(key_ref(key).key, value);
    }

    pub(crate) fn transition(&mut self, from: NodeId, to: NodeId) -> EdgeId {
        let port = |document: &GraphDocument, node: NodeId, key: &str| {
            document
                .node(node)
                .expect("the node exists")
                .ports
                .iter()
                .find(|port| port.definition.key.as_str() == key)
                .expect("the kind declares the port")
                .id
        };
        let id = EdgeId::new();
        let edge = GraphEdge {
            id,
            kind: key_ref(Keys::EDGE_TRANSITION),
            from: GraphEndpoint {
                node: from,
                port: Some(port(&self.document, from, Keys::PORT_STATE_OUT)),
            },
            to: GraphEndpoint {
                node: to,
                port: Some(port(&self.document, to, Keys::PORT_STATE_IN)),
            },
            order: None,
            properties: self
                .schema
                .edge_kind(&key_ref(Keys::EDGE_TRANSITION).key)
                .expect("the schema declares transitions")
                .default_properties(),
            extensions: Default::default(),
        };
        self.document.edges.push(edge);
        id
    }

    pub(crate) fn set_edge(&mut self, edge: EdgeId, key: &str, value: GraphValue) {
        self.document
            .edges
            .iter_mut()
            .find(|candidate| candidate.id == edge)
            .expect("the edge exists")
            .properties
            .insert(key_ref(key).key, value);
    }
}

pub(crate) fn text(value: &str) -> GraphValue {
    GraphValue::String(value.to_string())
}

/// A list of leaf names, as a state's enter, update and exit lists hold them.
pub(crate) fn text_list(values: &[&str]) -> GraphValue {
    GraphValue::List(acacia_graph::GraphListValue {
        element_type: key_ref(Keys::TYPE_STRING),
        values: values.iter().map(|value| text(value)).collect(),
    })
}

pub(crate) fn choice(key: &str) -> GraphValue {
    GraphValue::Enum(key_ref(key).key)
}

/// Resolves the assets a project holds and refuses the rest, as an import does.
struct KnownAssets(Vec<AssetId>);

impl GraphAssetResolver for KnownAssets {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        if self.0.contains(&asset) {
            Ok(asset)
        } else {
            Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "not in this project".to_string(),
            })
        }
    }
}

pub(crate) fn compile_with(
    document: &GraphDocument,
    assets: &[AssetId],
) -> (Result<GraphCompileOutput, GraphCompileError>, Vec<AssetId>) {
    let target = GraphTargetProfile::default();
    let mut resolver = KnownAssets(assets.to_vec());
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = BehaviorGraphCompiler::new().compile(document, &mut context);
    let (dependencies, _) = context.finish();
    (output, dependencies)
}

pub(crate) fn compile(document: &GraphDocument) -> GraphCompileOutput {
    compile_with(document, &[])
        .0
        .unwrap_or_else(|failure| panic!("the graph compiles: {:?}", failure.diagnostics))
}

/// The runtime bytes inside a compiled asset, read the way the managed asset reads them.
fn runtime_bytes(output: &GraphCompileOutput) -> Vec<u8> {
    let Value::Table(fields) = binary_value::decode(&output.bytes).expect("a binary value") else {
        panic!("the asset payload is a table");
    };
    assert_eq!(output.type_name, BEHAVIOR_GRAPH_ASSET_TYPE);
    assert_eq!(
        fields.get("type"),
        Some(&Value::String(BEHAVIOR_GRAPH_ASSET_TYPE.to_string()))
    );
    let Some(Value::String(encoded)) = fields.get("runtime_bytes_base64") else {
        panic!("the asset carries its runtime bytes");
    };
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("base64")
}

/// The errors of a document the compiler refuses.
fn errors(document: &GraphDocument) -> Vec<GraphDiagnostic> {
    let failure = compile_with(document, &[])
        .0
        .expect_err("the document does not compile");
    failure.diagnostics.into_iter().collect()
}

fn assert_on_node(errors: &[GraphDiagnostic], code: &str, node: NodeId) {
    assert!(
        errors
            .iter()
            .any(|error| error.code == code && error.element == Some(GraphElementId::Node(node))),
        "expected {code} on {node:?}, got {errors:#?}"
    );
}

/// For a rule between siblings, which of them it lands on follows their ids.
fn assert_on_one_of(errors: &[GraphDiagnostic], code: &str, nodes: &[NodeId]) {
    assert!(
        errors.iter().any(|error| error.code == code
            && nodes
                .iter()
                .any(|node| error.element == Some(GraphElementId::Node(*node)))),
        "expected {code} on one of {nodes:?}, got {errors:#?}"
    );
}

fn assert_on_edge(errors: &[GraphDiagnostic], code: &str, edge: EdgeId) {
    assert!(
        errors
            .iter()
            .any(|error| error.code == code && error.element == Some(GraphElementId::Edge(edge))),
        "expected {code} on {edge:?}, got {errors:#?}"
    );
}

#[test]
fn the_catalog_lists_the_behavior_graph_asset_type_under_the_behavior_package() {
    let behavior = acacia_engine_packages::package_spec("acacia-behavior").unwrap();

    assert!(behavior.asset_types.contains(&BEHAVIOR_GRAPH_ASSET_TYPE));
}
