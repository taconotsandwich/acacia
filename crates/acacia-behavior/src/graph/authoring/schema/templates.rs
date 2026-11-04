//! The graphs a new asset can start as. The compiler accepts each as it stands.

use acacia_graph::{
    GraphDocument, GraphId, GraphNode, GraphTemplate, GraphValue, NodeId, NodeKindDescriptor,
};

use super::super::keys::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphDescriptorKeys as Keys, behavior_graph_domain,
    key_ref,
};
use super::nodes::node_kinds;

/// Horizontal distance between the nodes of a template.
const STEP: f32 = 280.0;

pub(super) fn templates() -> Vec<GraphTemplate> {
    vec![state_machine(), parallel_regions()]
}

/// One state machine with its one initial state.
fn state_machine() -> GraphTemplate {
    let mut builder = TemplateBuilder::new();
    let root = builder.add(Keys::NODE_ROOT, None, 0.0);
    let main = builder.region(Keys::NODE_FSM, root, "Main");
    builder.initial_state(main, "Idle");
    builder.finish(Keys::TEMPLATE_STATE_MACHINE, "Behavior State Machine")
}

/// A root tree's Parallel running a gameplay and a body state machine, which
/// own different decisions about one entity and run side by side.
fn parallel_regions() -> GraphTemplate {
    let mut builder = TemplateBuilder::new();
    let root = builder.add(Keys::NODE_ROOT, None, 0.0);
    let tree = builder.region(Keys::NODE_BT, root, "Root");
    let parallel = builder.add(Keys::NODE_PARALLEL, Some(tree), 0.0);
    for (order, name) in ["Gameplay", "Body"].into_iter().enumerate() {
        let run = builder.add(Keys::NODE_RUN, Some(parallel), order as f32);
        builder.set_order(run, order as i32);
        let region = builder.region(Keys::NODE_FSM, run, name);
        builder.initial_state(region, "Idle");
    }
    builder.finish(Keys::TEMPLATE_PARALLEL_REGIONS, "Behavior Parallel Regions")
}

struct TemplateBuilder {
    kinds: Vec<NodeKindDescriptor>,
    nodes: Vec<GraphNode>,
}

impl TemplateBuilder {
    fn new() -> Self {
        Self {
            kinds: node_kinds(),
            nodes: Vec::new(),
        }
    }

    fn add(&mut self, key: &str, parent: Option<NodeId>, column: f32) -> NodeId {
        let kind = self
            .kinds
            .iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .expect("the template's node kinds are in the schema");
        let parent = parent.map(|id| {
            self.nodes
                .iter()
                .find(|node| node.id == id)
                .expect("the template adds parents first")
        });
        let node = kind
            .instantiate([column * STEP, 0.0], parent)
            .expect("the template's nodes stand where their kinds allow");
        let id = node.id;
        self.nodes.push(node);
        id
    }

    fn set_order(&mut self, id: NodeId, order: i32) {
        self.node(id).order = Some(order);
    }

    fn set(&mut self, id: NodeId, key: &str, value: GraphValue) {
        self.node(id).properties.insert(key_ref(key).key, value);
    }

    fn node(&mut self, id: NodeId) -> &mut GraphNode {
        self.nodes
            .iter_mut()
            .find(|node| node.id == id)
            .expect("the template adds a node before it edits it")
    }

    fn region(&mut self, key: &str, parent: NodeId, name: &str) -> NodeId {
        let region = self.add(key, Some(parent), 0.0);
        self.set(
            region,
            Keys::PROPERTY_NAME,
            GraphValue::String(name.to_string()),
        );
        region
    }

    fn initial_state(&mut self, fsm: NodeId, name: &str) {
        let state = self.add(Keys::NODE_STATE, Some(fsm), 0.0);
        self.set(
            state,
            Keys::PROPERTY_NAME,
            GraphValue::String(name.to_string()),
        );
        self.set(state, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));
    }

    fn finish(self, key: &str, display_name: &str) -> GraphTemplate {
        let mut document = GraphDocument::new(
            GraphId::new(),
            behavior_graph_domain(),
            BEHAVIOR_GRAPH_DOMAIN_VERSION,
        );
        document.nodes = self.nodes;
        GraphTemplate {
            reference: key_ref(key),
            display_name: display_name.to_string(),
            document,
            name_setting: None,
        }
    }
}
