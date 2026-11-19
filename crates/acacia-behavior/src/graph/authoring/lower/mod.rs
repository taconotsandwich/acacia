//! From an authored document to the runtime's raw graph. Every problem is a
//! diagnostic on the node or edge the author has to change; a document with
//! any error compiles to nothing.

use std::collections::HashSet;

use acacia_graph::{
    EdgeId, GraphCompileContext, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge,
    GraphElementId, GraphNode, GraphValue, NodeId, PropertyMap,
};

use super::super::binary::{RawGraph, RawRegion, RawRegionBody, RawRegionSource, RawSource};
use super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};
use crate::RootCompletion;

mod fsm;
mod tree;

pub(super) fn lower(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
    out: &mut GraphDiagnostics,
) -> Option<RawGraph> {
    let mut lowering = Lowering {
        graph,
        context,
        out,
        regions: Vec::new(),
        sources: Vec::new(),
        members: Vec::new(),
        region_names: HashSet::new(),
        reached: HashSet::new(),
        transitions: HashSet::new(),
    };
    let raw = lowering.root();
    lowering.report_unreached();
    raw
}

struct Lowering<'a, 'c> {
    graph: &'a GraphDocument,
    context: &'a mut GraphCompileContext<'c>,
    out: &'a mut GraphDiagnostics,
    regions: Vec<RawRegion>,
    sources: Vec<RawRegionSource>,
    /// The states or tree nodes lowered so far in the region being lowered.
    members: Vec<u128>,
    region_names: HashSet<String>,
    reached: HashSet<NodeId>,
    transitions: HashSet<EdgeId>,
}

impl<'a> Lowering<'a, '_> {
    fn root(&mut self) -> Option<RawGraph> {
        let graph = self.graph;
        let top = graph.children(None);
        let mut roots = top.into_iter().filter(|node| is(node, Keys::NODE_ROOT));
        let Some(root) = roots.next() else {
            self.out.push(GraphDiagnostic::error(
                "behavior.root_missing",
                "a Behavior Graph needs a Root node",
            ));
            return None;
        };
        self.reached.insert(root.id);
        for extra in roots {
            self.reached.insert(extra.id);
            self.node_error(
                extra,
                "behavior.root_duplicate",
                "a Behavior Graph has one Root node",
            );
        }
        let root_completion = match enum_value(&root.properties, Keys::PROPERTY_COMPLETION) {
            None | Some(Keys::COMPLETION_REPEAT) => RootCompletion::Repeat,
            Some(Keys::COMPLETION_FINISH) => RootCompletion::Finish,
            Some(other) => {
                self.property_error(
                    root,
                    Keys::PROPERTY_COMPLETION,
                    "behavior.property_value",
                    format!("'{other}' is not a root completion"),
                );
                RootCompletion::Repeat
            }
        };
        let target_brain = optional_text(&root.properties, Keys::PROPERTY_TARGET_BRAIN);
        let regions = region_children(graph, root);
        let &[region] = regions.as_slice() else {
            self.node_error(
                root,
                "behavior.root_region",
                "the Root holds exactly one state machine or behavior tree",
            );
            for region in regions {
                self.region(region, 1);
            }
            return None;
        };
        let root_region = self.region(region, 0)?;
        Some(RawGraph {
            root_completion,
            target_brain,
            root_region,
            regions: std::mem::take(&mut self.regions),
            source: Some(RawSource {
                graph: graph.id.uuid().as_u128(),
                revision: 0,
                regions: std::mem::take(&mut self.sources),
            }),
        })
    }

    /// Lower a region and everything inside it, and return its name. Reaches
    /// all of it even after an error, so one build reports every problem.
    fn region(&mut self, node: &'a GraphNode, depth: usize) -> Option<String> {
        self.reached.insert(node.id);
        let name = self.name(node);
        if let Some(name) = &name
            && !self.region_names.insert(name.clone())
        {
            self.property_error(
                node,
                Keys::PROPERTY_NAME,
                "behavior.duplicate_region",
                format!("another region is already named '{name}'"),
            );
        }
        let outer = std::mem::take(&mut self.members);
        let body = if is(node, Keys::NODE_FSM) {
            self.fsm(node, depth).map(RawRegionBody::Fsm)
        } else {
            self.tree(node, depth).map(RawRegionBody::BehaviorTree)
        };
        let members = std::mem::replace(&mut self.members, outer);
        let name = name?;
        self.regions.push(RawRegion {
            name: name.clone(),
            body: body?,
        });
        self.sources.push(RawRegionSource {
            region: node.id.uuid().as_u128(),
            members,
        });
        Some(name)
    }

    fn name(&mut self, node: &GraphNode) -> Option<String> {
        let name = text(&node.properties, Keys::PROPERTY_NAME);
        if name.trim().is_empty() {
            self.property_error(
                node,
                Keys::PROPERTY_NAME,
                "behavior.blank_name",
                "a name cannot be blank".to_string(),
            );
            return None;
        }
        Some(name.to_string())
    }

    /// Whatever the walk from the Root never reached stands somewhere the
    /// runtime has no place for, and an unclaimed edge joins no state machine.
    fn report_unreached(&mut self) {
        let graph = self.graph;
        for node in &graph.nodes {
            if !self.reached.contains(&node.id) {
                self.node_error(
                    node,
                    "behavior.misplaced_node",
                    format!("nothing runs a '{}' standing here", node.kind.key),
                );
            }
        }
        for edge in &graph.edges {
            if !self.transitions.contains(&edge.id) {
                self.edge_error(
                    edge,
                    "behavior.transition_region",
                    "a transition joins two states of one state machine".to_string(),
                );
            }
        }
    }

    fn node_error(&mut self, node: &GraphNode, code: &str, message: impl Into<String>) {
        self.out.push(
            GraphDiagnostic::error(code.to_string(), message.into())
                .with_element(GraphElementId::Node(node.id)),
        );
    }

    fn property_error(&mut self, node: &GraphNode, key: &str, code: &str, message: String) {
        self.out.push(
            GraphDiagnostic::error(code.to_string(), message)
                .with_element(GraphElementId::Node(node.id))
                .with_property(key_ref(key)),
        );
    }

    fn edge_error(&mut self, edge: &GraphEdge, code: &str, message: String) {
        self.out.push(
            GraphDiagnostic::error(code.to_string(), message)
                .with_element(GraphElementId::Edge(edge.id)),
        );
    }
}

fn is(node: &GraphNode, key: &str) -> bool {
    node.kind.key.as_str() == key
}

fn is_region(node: &GraphNode) -> bool {
    is(node, Keys::NODE_FSM) || is(node, Keys::NODE_BT)
}

fn is_tree_node(node: &GraphNode) -> bool {
    let key = node.kind.key.as_str();
    key.starts_with(Keys::TASK_KIND_PREFIX)
        || matches!(
            key,
            Keys::NODE_SEQUENCE
                | Keys::NODE_SELECTOR
                | Keys::NODE_PARALLEL
                | Keys::NODE_INVERT
                | Keys::NODE_REPEAT
                | Keys::NODE_COOLDOWN
                | Keys::NODE_TIMEOUT
                | Keys::NODE_GUARD
                | Keys::NODE_WAIT
                | Keys::NODE_TASK
                | Keys::NODE_CONDITION
                | Keys::NODE_RUN
        )
}

fn region_children<'a>(graph: &'a GraphDocument, owner: &GraphNode) -> Vec<&'a GraphNode> {
    graph
        .children(Some(owner.id))
        .into_iter()
        .filter(|node| is_region(node))
        .collect()
}

fn text<'p>(properties: &'p PropertyMap, key: &str) -> &'p str {
    match properties.get(&key_ref(key).key) {
        Some(GraphValue::String(value)) => value,
        _ => "",
    }
}

fn optional_text(properties: &PropertyMap, key: &str) -> Option<String> {
    let value = text(properties, key);
    (!value.trim().is_empty()).then(|| value.to_string())
}

fn enum_value<'p>(properties: &'p PropertyMap, key: &str) -> Option<&'p str> {
    match properties.get(&key_ref(key).key) {
        Some(GraphValue::Enum(value)) => Some(value.as_str()),
        _ => None,
    }
}

/// A duration property as seconds: zero while unset, `None` when the runtime
/// could not take it.
fn duration(properties: &PropertyMap, key: &str) -> Option<f32> {
    match properties.get(&key_ref(key).key) {
        None => Some(0.0),
        Some(GraphValue::F64(value)) => {
            let seconds = *value as f32;
            (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
        }
        Some(_) => None,
    }
}
