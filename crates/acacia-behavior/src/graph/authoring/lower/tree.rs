//! A behavior tree region: its composites, decorators and leaves, in the
//! order the author gave them, and the config bytes of its typed tasks.

use std::collections::BTreeMap;

use acacia_graph::{GraphDiagnostic, GraphElementId, GraphNode, GraphValue};

use super::super::super::binary::{MAX_BT_DEPTH, RawBtNode};
use super::super::encode::{ConfigValue, encode_config};
use super::super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};
use super::{Lowering, duration, enum_value, is_tree_node, optional_text, region_children};
use crate::{AbortPolicy, BtNodeKind, ParallelPolicy};

impl<'a> Lowering<'a, '_> {
    pub(super) fn tree(&mut self, region: &'a GraphNode, depth: usize) -> Option<RawBtNode> {
        let graph = self.graph;
        let nodes: Vec<_> = graph
            .children(Some(region.id))
            .into_iter()
            .filter(|node| is_tree_node(node))
            .collect();
        match nodes.as_slice() {
            &[node] => self.tree_node(node, depth),
            more => {
                self.node_error(
                    region,
                    "behavior.tree_root",
                    "a behavior tree has exactly one root node",
                );
                for node in more.iter().copied() {
                    self.tree_node(node, depth);
                }
                None
            }
        }
    }

    fn tree_node(&mut self, node: &'a GraphNode, depth: usize) -> Option<RawBtNode> {
        self.reached.insert(node.id);
        if depth >= MAX_BT_DEPTH {
            self.node_error(
                node,
                "behavior.too_deep",
                "the graph nests deeper than the runtime reads",
            );
            return None;
        }
        self.members.push(node.id.uuid().as_u128());
        let mut raw = RawBtNode {
            kind: BtNodeKind::Task,
            children: Vec::new(),
            leaf_name: None,
            parallel_policy: ParallelPolicy::RequireOne,
            abort_policy: AbortPolicy::None,
            repeat_count: -1,
            seconds: 0.0,
            config: None,
        };
        let key = node.kind.key.as_str();
        if let Some(task) = key.strip_prefix(Keys::TASK_KIND_PREFIX) {
            raw.leaf_name = Some(task.to_string());
            raw.config = Some(self.task_config(node));
            return Some(raw);
        }
        match key {
            Keys::NODE_SEQUENCE => raw.kind = BtNodeKind::Sequence,
            Keys::NODE_SELECTOR => raw.kind = BtNodeKind::Selector,
            Keys::NODE_PARALLEL => {
                raw.kind = BtNodeKind::Parallel;
                raw.parallel_policy = match enum_value(&node.properties, Keys::PROPERTY_POLICY) {
                    None | Some(Keys::POLICY_REQUIRE_ALL) => ParallelPolicy::RequireAll,
                    Some(Keys::POLICY_REQUIRE_ONE) => ParallelPolicy::RequireOne,
                    Some(other) => {
                        self.property_error(
                            node,
                            Keys::PROPERTY_POLICY,
                            "behavior.property_value",
                            format!("'{other}' is not a parallel policy"),
                        );
                        ParallelPolicy::RequireAll
                    }
                };
            }
            Keys::NODE_INVERT => raw.kind = BtNodeKind::Invert,
            Keys::NODE_REPEAT => {
                raw.kind = BtNodeKind::Repeat;
                raw.repeat_count = self.repeat_count(node);
            }
            Keys::NODE_COOLDOWN => {
                raw.kind = BtNodeKind::Cooldown;
                raw.seconds = self.seconds(node);
            }
            Keys::NODE_TIMEOUT => {
                raw.kind = BtNodeKind::Timeout;
                raw.seconds = self.seconds(node);
            }
            Keys::NODE_GUARD => {
                raw.kind = BtNodeKind::Guard;
                raw.leaf_name = self.leaf(node);
                raw.abort_policy = self.abort(node);
            }
            Keys::NODE_WAIT => {
                raw.kind = BtNodeKind::Wait;
                raw.seconds = self.seconds(node);
                return Some(raw);
            }
            Keys::NODE_TASK => {
                raw.kind = BtNodeKind::Task;
                raw.leaf_name = self.leaf(node);
                return Some(raw);
            }
            Keys::NODE_CONDITION => {
                raw.kind = BtNodeKind::Condition;
                raw.leaf_name = self.leaf(node);
                return Some(raw);
            }
            Keys::NODE_RUN => {
                raw.kind = BtNodeKind::Run;
                let regions = region_children(self.graph, node);
                let &[region] = regions.as_slice() else {
                    self.node_error(
                        node,
                        "behavior.run_region",
                        "a Run holds exactly one state machine or behavior tree",
                    );
                    for region in regions {
                        self.region(region, depth + 1);
                    }
                    return None;
                };
                raw.leaf_name = Some(self.region(region, depth + 1)?);
                return Some(raw);
            }
            _ => return None,
        }

        let children: Vec<_> = self
            .graph
            .children(Some(node.id))
            .into_iter()
            .filter(|child| is_tree_node(child))
            .collect();
        let composite = matches!(
            raw.kind,
            BtNodeKind::Sequence | BtNodeKind::Selector | BtNodeKind::Parallel
        );
        if composite && children.is_empty() {
            self.node_error(
                node,
                "behavior.composite_children",
                "a composite needs at least one child",
            );
        } else if !composite && children.len() != 1 {
            self.node_error(
                node,
                "behavior.decorator_child",
                "a decorator has exactly one child",
            );
        }
        let mut complete = true;
        for child in children {
            match self.tree_node(child, depth + 1) {
                Some(child) => raw.children.push(child),
                None => complete = false,
            }
        }
        complete.then_some(raw)
    }

    /// A typed task's values: the kinds its fields hold, sorted by the encoder.
    /// A cleared reference is a field left to its default.
    fn task_config(&mut self, node: &GraphNode) -> Vec<u8> {
        let mut fields = BTreeMap::new();
        for (key, value) in &node.properties {
            let Some(name) = key.as_str().strip_prefix(Keys::TASK_FIELD_PREFIX) else {
                continue;
            };
            let encoded = match value {
                GraphValue::Bool(value) => Some(ConfigValue::Bool(*value)),
                GraphValue::I64(value) => i32::try_from(*value).ok().map(ConfigValue::Int),
                GraphValue::F64(value) => {
                    let single = *value as f32;
                    single.is_finite().then_some(ConfigValue::Float(single))
                }
                GraphValue::String(value) => Some(ConfigValue::String(value.clone())),
                GraphValue::Enum(member) => {
                    let member = member.as_str();
                    Some(ConfigValue::Enum(
                        member.rsplit('.').next().unwrap_or(member).to_string(),
                    ))
                }
                GraphValue::Asset(_) if value.is_nil_reference() => continue,
                GraphValue::Asset(asset) => {
                    match self
                        .context
                        .resolve_asset(asset.asset, asset.expected.as_ref())
                    {
                        Ok(resolved) => Some(ConfigValue::AssetRef(resolved)),
                        Err(error) => {
                            self.out.push(
                                GraphDiagnostic::error(
                                    "behavior.task_asset",
                                    format!("field '{name}' cannot resolve its asset: {error}"),
                                )
                                .with_element(GraphElementId::Node(node.id))
                                .with_property(key_ref(key.as_str())),
                            );
                            continue;
                        }
                    }
                }
                GraphValue::U64(value) => u32::try_from(*value).ok().map(ConfigValue::Identifier),
                _ => None,
            };
            let Some(encoded) = encoded else {
                self.out.push(
                    GraphDiagnostic::error(
                        "behavior.task_value",
                        format!("field '{name}' holds a value a task config cannot carry"),
                    )
                    .with_element(GraphElementId::Node(node.id))
                    .with_property(key_ref(key.as_str())),
                );
                continue;
            };
            fields.insert(name.to_string(), encoded);
        }
        encode_config(&fields)
    }

    fn leaf(&mut self, node: &GraphNode) -> Option<String> {
        let leaf = optional_text(&node.properties, Keys::PROPERTY_LEAF);
        if leaf.is_none() {
            self.property_error(
                node,
                Keys::PROPERTY_LEAF,
                "behavior.blank_leaf",
                "this node names the leaf it calls".to_string(),
            );
        }
        leaf
    }

    fn seconds(&mut self, node: &GraphNode) -> f32 {
        duration(&node.properties, Keys::PROPERTY_SECONDS).unwrap_or_else(|| {
            self.property_error(
                node,
                Keys::PROPERTY_SECONDS,
                "behavior.seconds",
                "a duration is a finite, non-negative number of seconds".to_string(),
            );
            0.0
        })
    }

    fn repeat_count(&mut self, node: &GraphNode) -> i32 {
        match node.properties.get(&key_ref(Keys::PROPERTY_COUNT).key) {
            None => -1,
            Some(GraphValue::I64(value))
                if *value == -1 || (*value > 0 && i32::try_from(*value).is_ok()) =>
            {
                *value as i32
            }
            Some(_) => {
                self.property_error(
                    node,
                    Keys::PROPERTY_COUNT,
                    "behavior.repeat_count",
                    "a repeat count is -1 for forever, or positive".to_string(),
                );
                -1
            }
        }
    }

    fn abort(&mut self, node: &GraphNode) -> AbortPolicy {
        match enum_value(&node.properties, Keys::PROPERTY_ABORT) {
            None | Some(Keys::ABORT_NONE) => AbortPolicy::None,
            Some(Keys::ABORT_SELF) => AbortPolicy::SelfOnly,
            Some(Keys::ABORT_LOWER_PRIORITY) => AbortPolicy::LowerPriority,
            Some(Keys::ABORT_BOTH) => AbortPolicy::Both,
            Some(other) => {
                self.property_error(
                    node,
                    Keys::PROPERTY_ABORT,
                    "behavior.property_value",
                    format!("'{other}' is not an abort policy"),
                );
                AbortPolicy::None
            }
        }
    }
}
