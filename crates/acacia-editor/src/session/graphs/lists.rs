use acacia_graph::{GraphListValue, PropertyDescriptor};

use super::editing::{parse_graph_value_component_text, parse_graph_value_text};
use super::*;
use crate::state::ComponentArrayOp;

impl EditorSession {
    /// Insert, remove or move one element of a list property as one Graph
    /// transaction and one exact-byte history entry. An insert adds the element
    /// the schema declares, else a copy of the last element, else the first
    /// element of the list's declared default, and is refused when there is none.
    pub fn edit_graph_node_list(
        &mut self,
        node: &str,
        property: &str,
        op: ComponentArrayOp,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self
            .authored_list(node, property)
            .and_then(|(node, key, list)| {
                let element = self.new_node_list_element(node, &key, &list);
                let (label, list) = apply_list_op(&key, list, op, element)?;
                Ok((label, node, key, list))
            });
        match edited {
            Ok((label, node, property, list)) => self.apply_graph_commands(
                label,
                vec![GraphCommand::SetNodeProperty {
                    node,
                    property,
                    value: Some(GraphValue::List(list)),
                }],
            ),
            Err(error) => (
                self.report_graph_error("Graph list edit failed", error),
                None,
            ),
        }
    }

    /// Commit one list element from a control's text, or one `component` of a
    /// multi-component element, parsed against the element's existing variant.
    /// The whole list commits through the same transaction as any property edit.
    pub fn set_graph_node_list_element_by_text(
        &mut self,
        node: &str,
        property: &str,
        index: usize,
        component: Option<usize>,
        text: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self
            .authored_list(node, property)
            .and_then(|(node, key, mut list)| {
                let element = list.values.get_mut(index).ok_or_else(|| {
                    GraphAuthoringError::InvalidEdit(format!("list '{key}' has no element {index}"))
                })?;
                *element = match component {
                    Some(component) => parse_graph_value_component_text(element, component, text)?,
                    None => parse_graph_value_text(element, text)?,
                };
                Ok((node, key, list))
            });
        match edited {
            Ok((node, property, list)) => {
                self.set_graph_node_property(node, property, Some(GraphValue::List(list)))
            }
            Err(error) => (
                self.report_graph_error("Graph list edit failed", error),
                None,
            ),
        }
    }

    fn authored_list(
        &self,
        node: &str,
        property: &str,
    ) -> Result<(NodeId, DescriptorKey, GraphListValue), GraphAuthoringError> {
        let id = node
            .parse::<NodeId>()
            .map_err(|_| GraphAuthoringError::InvalidElementId(node.to_string()))?;
        let key = DescriptorKey::new(property)
            .map_err(|error| GraphAuthoringError::InvalidEdit(error.to_string()))?;
        let session = self
            .graph
            .session
            .as_ref()
            .ok_or(GraphAuthoringError::NoOpenGraph)?;
        let graph = session.source().graph();
        let model = graph
            .node(id)
            .ok_or_else(|| GraphAuthoringError::InvalidElementId(node.to_string()))?;
        match self.graph.schemas.field_value(graph, model, &key) {
            Some(GraphValue::List(list)) => Ok((id, key, list)),
            _ => Err(GraphAuthoringError::InvalidEdit(format!(
                "node {id} has no list property '{key}'"
            ))),
        }
    }

    /// What a new element of the list on `node` starts as.
    fn new_node_list_element(
        &self,
        node: NodeId,
        key: &DescriptorKey,
        list: &GraphListValue,
    ) -> Option<GraphValue> {
        let declared = self.graph.session.as_ref().and_then(|session| {
            let graph = session.source().graph();
            self.graph
                .schemas
                .declared_property(graph, graph.node(node)?, key)
        });
        new_list_element(declared, list)
    }
}

/// What a new element of `list` starts as: the element `declared` names, else
/// a copy of the last element, else the first element of its declared default.
pub(super) fn new_list_element(
    declared: Option<&PropertyDescriptor>,
    list: &GraphListValue,
) -> Option<GraphValue> {
    declared
        .and_then(|declared| declared.element.clone())
        .or_else(|| list.values.last().cloned())
        .or_else(|| match declared?.default_value.as_ref()? {
            GraphValue::List(list) => list.values.first().cloned(),
            _ => None,
        })
}

/// `list` after `op`, and the label of the edit. An insert adds `element`.
pub(super) fn apply_list_op(
    key: &DescriptorKey,
    mut list: GraphListValue,
    op: ComponentArrayOp,
    element: Option<GraphValue>,
) -> Result<(&'static str, GraphListValue), GraphAuthoringError> {
    let len = list.values.len();
    let label = match op {
        ComponentArrayOp::Insert => {
            let element = element.ok_or_else(|| {
                GraphAuthoringError::InvalidEdit(format!(
                    "list '{key}' is empty and its schema declares no element to add"
                ))
            })?;
            list.values.push(element);
            "Add list element"
        }
        ComponentArrayOp::Remove(index) if index < len => {
            list.values.remove(index);
            "Remove list element"
        }
        ComponentArrayOp::Move { from, to } if from < len && to < len => {
            let element = list.values.remove(from);
            list.values.insert(to, element);
            "Move list element"
        }
        _ => {
            return Err(GraphAuthoringError::InvalidEdit(format!(
                "list '{key}' has {len} elements; the edit is out of range"
            )));
        }
    };
    Ok((label, list))
}
