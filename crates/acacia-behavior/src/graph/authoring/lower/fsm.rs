//! A state machine region: its states, what they call, the region each may
//! hold, and the transition edges between them.

use std::collections::HashMap;

use acacia_graph::{GraphEdge, GraphNode, GraphValue};

use super::super::super::binary::{RawFsmRegion, RawFsmState, RawFsmTransition};
use super::super::keys::{BehaviorGraphDescriptorKeys as Keys, key_ref};
use super::{Lowering, duration, enum_value, is, optional_text, region_children};
use crate::LayerStatus;

/// The transition source the runtime reads as "from any state".
const ANY_STATE: &str = "*";

impl<'a> Lowering<'a, '_> {
    pub(super) fn fsm(&mut self, region: &'a GraphNode, depth: usize) -> Option<RawFsmRegion> {
        let graph = self.graph;
        let mut states = Vec::new();
        let mut members = HashMap::new();
        let mut initial = Vec::new();
        let mut complete = true;
        for child in graph.children(Some(region.id)) {
            if is(child, Keys::NODE_ANY_STATE) {
                self.reached.insert(child.id);
                members.insert(child.id, ANY_STATE.to_string());
            } else if is(child, Keys::NODE_STATE) {
                self.reached.insert(child.id);
                let Some(state) = self.state(child, depth) else {
                    complete = false;
                    continue;
                };
                if members.values().any(|name| name == &state.name) {
                    self.property_error(
                        child,
                        Keys::PROPERTY_NAME,
                        "behavior.duplicate_state",
                        format!("another state here is already named '{}'", state.name),
                    );
                }
                members.insert(child.id, state.name.clone());
                if matches!(
                    child.properties.get(&key_ref(Keys::PROPERTY_INITIAL).key),
                    Some(GraphValue::Bool(true))
                ) {
                    initial.push((child, state.name.clone()));
                }
                states.push(state);
                self.members.push(child.id.uuid().as_u128());
            }
        }
        if states.is_empty() && complete {
            self.node_error(
                region,
                "behavior.fsm_empty",
                "a state machine needs at least one state",
            );
        } else if initial.is_empty() && complete {
            self.node_error(
                region,
                "behavior.initial_state",
                "a state machine needs one state marked initial",
            );
        }
        for (extra, _) in initial.iter().skip(1) {
            self.property_error(
                extra,
                Keys::PROPERTY_INITIAL,
                "behavior.initial_state",
                "a state machine has only one initial state".to_string(),
            );
        }

        let mut transitions = Vec::new();
        for edge in &graph.edges {
            let (Some(from), Some(to)) = (members.get(&edge.from.node), members.get(&edge.to.node))
            else {
                continue;
            };
            if to == ANY_STATE {
                continue;
            }
            self.transitions.insert(edge.id);
            if let Some(transition) = self.transition(edge, from, to) {
                transitions.push(transition);
            }
        }
        Some(RawFsmRegion {
            initial_state: initial.first().map(|(_, name)| name.clone()),
            states,
            transitions,
        })
    }

    fn state(&mut self, node: &'a GraphNode, depth: usize) -> Option<RawFsmState> {
        let name = self.name(node);
        if name.as_deref() == Some(ANY_STATE) {
            self.property_error(
                node,
                Keys::PROPERTY_NAME,
                "behavior.reserved_name",
                format!("'{ANY_STATE}' is the name of Any State"),
            );
        }
        let on_enter = self.leaf_list(node, Keys::PROPERTY_ON_ENTER);
        let on_update = self.leaf_list(node, Keys::PROPERTY_ON_UPDATE);
        let on_exit = self.leaf_list(node, Keys::PROPERTY_ON_EXIT);
        let terminal = match enum_value(&node.properties, Keys::PROPERTY_TERMINAL) {
            Some(key) => self.status(key).unwrap_or_else(|| {
                self.property_error(
                    node,
                    Keys::PROPERTY_TERMINAL,
                    "behavior.property_value",
                    format!("'{key}' is not a status"),
                );
                None
            }),
            None => None,
        };
        let regions = region_children(self.graph, node);
        let body = match regions.as_slice() {
            [] => None,
            &[region] => self.region(region, depth + 1),
            more => {
                self.node_error(
                    node,
                    "behavior.state_body",
                    "a state holds at most one state machine or behavior tree",
                );
                for region in more.iter().copied() {
                    self.region(region, depth + 1);
                }
                None
            }
        };
        Some(RawFsmState {
            name: name?,
            on_enter,
            on_update,
            on_exit,
            body,
            terminal,
        })
    }

    fn transition(&mut self, edge: &GraphEdge, from: &str, to: &str) -> Option<RawFsmTransition> {
        if edge.kind.key.as_str() != Keys::EDGE_TRANSITION {
            self.edge_error(
                edge,
                "behavior.edge_kind",
                format!("'{}' is not a transition", edge.kind.key),
            );
            return None;
        }
        let condition = optional_text(&edge.properties, Keys::PROPERTY_CONDITION);
        let guard = optional_text(&edge.properties, Keys::PROPERTY_GUARD);
        let priority = match edge.properties.get(&key_ref(Keys::PROPERTY_PRIORITY).key) {
            None => 0,
            Some(GraphValue::I64(value)) if i32::try_from(*value).is_ok() => *value as i32,
            Some(_) => {
                self.edge_error(
                    edge,
                    "behavior.transition_priority",
                    "a transition's priority is a 32-bit integer".to_string(),
                );
                0
            }
        };
        let delay = match duration(&edge.properties, Keys::PROPERTY_DELAY) {
            Some(delay) => delay,
            None => {
                self.edge_error(
                    edge,
                    "behavior.transition_delay",
                    "a transition's delay is a finite, non-negative number of seconds".to_string(),
                );
                0.0
            }
        };
        let on_status = match enum_value(&edge.properties, Keys::PROPERTY_ON_STATUS) {
            Some(key) => match self.status(key) {
                Some(status) => status,
                None => {
                    self.edge_error(
                        edge,
                        "behavior.property_value",
                        format!("'{key}' is not a status"),
                    );
                    None
                }
            },
            None => None,
        };
        if on_status.is_some() && (condition.is_some() || guard.is_some() || delay != 0.0) {
            self.edge_error(
                edge,
                "behavior.transition_mixed",
                "a transition on the body's status has no condition, guard or delay".to_string(),
            );
        }
        Some(RawFsmTransition {
            from: from.to_string(),
            to: to.to_string(),
            priority,
            delay,
            condition,
            guard,
            on_status,
        })
    }

    fn leaf_list(&mut self, node: &GraphNode, key: &str) -> Vec<String> {
        let Some(GraphValue::List(list)) = node.properties.get(&key_ref(key).key) else {
            return Vec::new();
        };
        let mut leaves = Vec::with_capacity(list.values.len());
        for value in &list.values {
            match value {
                GraphValue::String(leaf) if !leaf.trim().is_empty() => leaves.push(leaf.clone()),
                _ => self.property_error(
                    node,
                    key,
                    "behavior.blank_leaf",
                    "this list holds a leaf with no name".to_string(),
                ),
            }
        }
        leaves
    }

    /// The status a choice names: the outer `None` when it names none at all,
    /// the inner one for the explicit "none".
    fn status(&self, key: &str) -> Option<Option<LayerStatus>> {
        match key {
            Keys::STATUS_NONE => Some(None),
            Keys::STATUS_RUNNING => Some(Some(LayerStatus::Running)),
            Keys::STATUS_SUCCESS => Some(Some(LayerStatus::Success)),
            Keys::STATUS_FAILURE => Some(Some(LayerStatus::Failure)),
            _ => None,
        }
    }
}
