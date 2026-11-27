//! What an edge holds: the properties its schema declares, edited the way a
//! node's fields are.

use acacia_graph::PropertyDescriptor;

use super::editing::{empty_text_unsets, parse_graph_value_component_text, parse_graph_value_text};
use super::lifecycle::enum_options;
use super::lists::{apply_list_op, new_list_element, set_list_element_text};
use super::*;
use acacia_editor::state::ComponentArrayOp;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Whether `id` names an edge of the open Graph.
    pub fn graph_has_edge(&self, id: &str) -> bool {
        let Ok(id) = id.parse::<EdgeId>() else {
            return false;
        };
        self.graph().session.as_ref().is_some_and(|session| {
            session
                .source()
                .graph()
                .edges
                .iter()
                .any(|edge| edge.id == id)
        })
    }

    /// The selectable options for an enum-valued edge property, as
    /// `graph_node_property_options` gives for a node.
    pub fn graph_edge_property_options(&self, edge: &str, property: &str) -> Vec<GraphEnumOption> {
        let (Ok(id), Ok(key), Some(session)) = (
            edge.parse::<EdgeId>(),
            DescriptorKey::new(property),
            self.graph().session.as_ref(),
        ) else {
            return Vec::new();
        };
        let graph = session.source().graph();
        let Some(target) = graph.edges.iter().find(|edge| edge.id == id) else {
            return Vec::new();
        };
        if let Some(GraphValue::Variable(held)) =
            self.graph().schemas.edge_field_value(graph, target, &key)
        {
            let declared = self
                .graph()
                .schemas
                .declared_edge_property(graph, target, &key);
            return self.variable_options(graph, held, declared.map(|field| &field.value_type));
        }
        enum_options(
            target.properties.get(&key),
            self.graph()
                .schemas
                .declared_edge_property(graph, target, &key),
            graph
                .edges
                .iter()
                .filter_map(|edge| edge.properties.get(&key)),
        )
    }

    /// The edge `id` names, `property`'s key, and what a field for it edits.
    fn edge_field(
        &self,
        id: &str,
        property: &str,
    ) -> Result<(EdgeId, DescriptorKey, GraphValue), GraphAuthoringError> {
        let edge = id
            .parse::<EdgeId>()
            .map_err(|_| GraphAuthoringError::InvalidElementId(id.to_string()))?;
        let key = DescriptorKey::new(property)
            .map_err(|error| GraphAuthoringError::InvalidEdit(error.to_string()))?;
        let session = self
            .graph()
            .session
            .as_ref()
            .ok_or(GraphAuthoringError::NoOpenGraph)?;
        let graph = session.source().graph();
        let model = graph
            .edges
            .iter()
            .find(|candidate| candidate.id == edge)
            .ok_or_else(|| GraphAuthoringError::InvalidElementId(id.to_string()))?;
        let value = self
            .graph()
            .schemas
            .edge_field_value(graph, model, &key)
            .ok_or_else(|| {
                GraphAuthoringError::InvalidEdit(format!(
                    "edge {edge} has no authored property '{key}'"
                ))
            })?;
        Ok((edge, key, value))
    }

    fn declared_edge_property(
        &self,
        edge: EdgeId,
        key: &DescriptorKey,
    ) -> Option<&PropertyDescriptor> {
        let graph = self.graph().session.as_ref()?.source().graph();
        let model = graph.edges.iter().find(|candidate| candidate.id == edge)?;
        self.graph()
            .schemas
            .declared_edge_property(graph, model, key)
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    pub fn set_graph_edge_property(
        &mut self,
        edge: EdgeId,
        property: DescriptorKey,
        value: Option<GraphValue>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands(
            "Set Graph edge property",
            vec![GraphCommand::SetEdgeProperty {
                edge,
                property,
                value,
            }],
        )
    }

    /// Commit a control's text as `set_graph_node_property_by_text` does for a
    /// node.
    pub fn set_graph_edge_property_by_text(
        &mut self,
        edge: &str,
        property: &str,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self
            .edge_field(edge, property)
            .and_then(|(id, key, current)| {
                let unsets = value.trim().is_empty()
                    && self
                        .declared_edge_property(id, &key)
                        .is_some_and(|declared| empty_text_unsets(declared, &current));
                let value = if unsets {
                    None
                } else {
                    Some(parse_graph_value_text(&current, value)?)
                };
                Ok((id, key, value))
            });
        match edited {
            Ok((edge, property, value)) => self.set_graph_edge_property(edge, property, value),
            Err(error) => (
                self.report_graph_error("Graph property edit failed", error),
                None,
            ),
        }
    }

    /// Commit one component of a multi-component property, as
    /// `set_graph_node_property_component_by_text` does for a node.
    pub fn set_graph_edge_property_component_by_text(
        &mut self,
        edge: &str,
        property: &str,
        component: usize,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.commit_edge_field(edge, property, |current| {
            parse_graph_value_component_text(current, component, value)
        })
    }

    /// Insert, remove or move one element of a list property, as
    /// `edit_graph_node_list` does for a node.
    pub fn edit_graph_edge_list(
        &mut self,
        edge: &str,
        property: &str,
        op: ComponentArrayOp,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self
            .edge_field(edge, property)
            .and_then(|(id, key, current)| {
                let GraphValue::List(list) = current else {
                    return Err(not_a_list(id, &key));
                };
                let element = new_list_element(self.declared_edge_property(id, &key), &list);
                let (label, list) = apply_list_op(&key, list, op, element)?;
                Ok((label, id, key, list))
            });
        match edited {
            Ok((label, edge, property, list)) => self.apply_graph_commands(
                label,
                vec![GraphCommand::SetEdgeProperty {
                    edge,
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

    /// Commit one list element from a control's text, as
    /// `set_graph_node_list_element_by_text` does for a node.
    pub fn set_graph_edge_list_element_by_text(
        &mut self,
        edge: &str,
        property: &str,
        index: usize,
        fields: &[&str],
        component: Option<usize>,
        text: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.commit_edge_field(edge, property, |current| {
            let GraphValue::List(list) = current else {
                return Err(GraphAuthoringError::InvalidEdit(format!(
                    "edge property '{property}' is not a list"
                )));
            };
            let mut list = list.clone();
            set_list_element_text(&mut list, property, index, fields, component, text)?;
            Ok(GraphValue::List(list))
        })
    }

    fn commit_edge_field(
        &mut self,
        edge: &str,
        property: &str,
        edit: impl FnOnce(&GraphValue) -> Result<GraphValue, GraphAuthoringError>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self
            .edge_field(edge, property)
            .and_then(|(id, key, current)| Ok((id, key, edit(&current)?)));
        match edited {
            Ok((edge, property, value)) => {
                self.set_graph_edge_property(edge, property, Some(value))
            }
            Err(error) => (
                self.report_graph_error("Graph property edit failed", error),
                None,
            ),
        }
    }
}

fn not_a_list(edge: EdgeId, key: &DescriptorKey) -> GraphAuthoringError {
    GraphAuthoringError::InvalidEdit(format!("edge {edge} has no list property '{key}'"))
}
