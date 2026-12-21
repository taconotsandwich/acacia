//! What a Graph holds besides its nodes and edges: the settings and variables
//! its schema lets an author declare.

use acacia_core::VariableScope;
use acacia_graph::{DescriptorRef, GraphDocument, GraphVariable, OpaqueTable, VariableId};

use super::editing::{empty_text_unsets, parse_graph_value_component_text, parse_graph_value_text};
use super::*;

type DocumentEdit = Result<(&'static str, Vec<GraphCommand>), GraphAuthoringError>;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Whether `id` names the open Graph itself.
    pub fn graph_is_document(&self, id: &str) -> bool {
        self.open_document().is_ok_and(|graph| graph.id.to_string() == id)
    }

    /// Whether `id` names a variable of the open Graph.
    pub fn graph_has_variable(&self, id: &str) -> bool {
        self.open_document()
            .is_ok_and(|graph| graph.variables.iter().any(|variable| variable.id.to_string() == id))
    }

    fn setting_edit(&self, setting: &str, component: Option<usize>, text: &str) -> DocumentEdit {
        let graph = self.open_document()?;
        let key = DescriptorKey::new(setting).map_err(|error| GraphAuthoringError::InvalidEdit(error.to_string()))?;
        let declared = self
            .graph()
            .schemas
            .get(&graph.domain.key)
            .and_then(|schema| schema.settings.iter().find(|declared| declared.reference.key == key))
            .ok_or_else(|| GraphAuthoringError::InvalidEdit(format!("this Graph has no setting '{setting}'")))?;
        let current = graph
            .settings
            .get(&key)
            .cloned()
            .or_else(|| declared.field_value())
            .ok_or_else(|| GraphAuthoringError::InvalidEdit(format!("setting '{setting}' has no value kind")))?;
        let value = if text.trim().is_empty() && empty_text_unsets(declared, &current) {
            None
        } else {
            Some(parse_field(&current, component, text)?)
        };
        Ok((
            "Set graph setting",
            vec![GraphCommand::SetGraphSetting { setting: key, value }],
        ))
    }

    fn new_variable_in_session(
        &self,
        session_id: GraphSessionId,
        data_type: &str,
        name: Option<&str>,
        default_value: Option<&str>,
    ) -> Result<GraphVariable, GraphAuthoringError> {
        let graph = self.session_document(session_id)?;
        let offered = self
            .graph()
            .schemas
            .get(&graph.domain.key)
            .and_then(|schema| {
                schema
                    .variable_types
                    .iter()
                    .find(|offered| offered.data_type.key.as_str() == data_type)
            })
            .ok_or_else(|| {
                GraphAuthoringError::InvalidEdit(format!("this Graph offers no variables of type '{data_type}'"))
            })?;
        let resolved_name = match name {
            Some(custom) => {
                let trimmed = custom.trim();
                if trimmed.is_empty() {
                    return Err(GraphAuthoringError::InvalidEdit("a variable needs a name".to_string()));
                }
                trimmed.to_string()
            }
            None => unused_name(graph, &offered.display_name),
        };
        let resolved_default = match default_value {
            Some(text) => {
                let base = offered.default_value.as_ref().ok_or_else(|| {
                    GraphAuthoringError::InvalidEdit(format!("variable type '{data_type}' holds no default"))
                })?;
                Some(parse_graph_value_text(base, text)?)
            }
            None => offered.default_value.clone(),
        };
        Ok(GraphVariable {
            id: VariableId::new(),
            name: resolved_name,
            data_type: offered.data_type.clone(),
            scope: VariableScope::Input,
            default_value: resolved_default,
            order: graph
                .variables
                .iter()
                .map(|variable| variable.order + 1)
                .max()
                .unwrap_or(0),
            extensions: OpaqueTable::new(),
        })
    }

    /// The options of a field that names a variable: nothing, or a variable of
    /// the data type `value_type` holds. A variable it already names stays
    /// among them whatever its type; a type that says nothing offers them all.
    pub(super) fn variable_options(
        &self,
        graph: &GraphDocument,
        held: VariableId,
        value_type: Option<&DescriptorRef>,
    ) -> Vec<GraphEnumOption> {
        let accepted = value_type.and_then(|value_type| {
            self.graph()
                .schemas
                .get(&graph.domain.key)?
                .types
                .iter()
                .find(|declared| declared.reference.key == value_type.key)?
                .variable_type
                .as_ref()
        });
        let none = GraphEnumOption {
            selected: held.is_nil(),
            label: "None".to_string(),
            value: String::new(),
        };
        let named = graph
            .variables
            .iter()
            .filter(|variable| {
                variable.id == held || accepted.is_none_or(|accepted| accepted.key == variable.data_type.key)
            })
            .map(|variable| GraphEnumOption {
                selected: variable.id == held,
                label: variable.name.clone(),
                value: variable.id.to_string(),
            });
        std::iter::once(none).chain(named).collect()
    }

    fn open_document(&self) -> Result<&GraphDocument, GraphAuthoringError> {
        let session = self.graph().active_session().ok_or(GraphAuthoringError::NoOpenGraph)?;
        Ok(session.source().graph())
    }

    fn session_document(&self, session_id: GraphSessionId) -> Result<&GraphDocument, GraphAuthoringError> {
        let session = self
            .graph()
            .session(session_id)
            .ok_or(GraphAuthoringError::UnknownSession(session_id))?;
        Ok(session.source().graph())
    }

    fn session_variable(&self, session_id: GraphSessionId, id: &str) -> Result<&GraphVariable, GraphAuthoringError> {
        self.session_document(session_id)?
            .variables
            .iter()
            .find(|variable| variable.id.to_string() == id)
            .ok_or_else(|| GraphAuthoringError::InvalidElementId(id.to_string()))
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Commit one setting the schema declares from a control's text, or one
    /// `component` of a multi-component setting. Empty text unsets a field the
    /// schema starts from a blank.
    pub fn set_graph_setting_by_text(
        &mut self,
        setting: &str,
        component: Option<usize>,
        text: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph document edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let edited = self.setting_edit(setting, component, text);
        self.commit_document_edit_in_session(session_id, edited)
    }

    /// Add a variable of a type the schema offers, named after the type and
    /// holding the default the type starts from.
    pub fn create_graph_variable(&mut self, data_type: &str) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph document edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.create_graph_variable_in_session(session_id, data_type, None, None)
    }

    /// Add a variable in `session_id`, optionally overriding its initial name
    /// and default value text.
    pub fn create_graph_variable_in_session(
        &mut self,
        session_id: GraphSessionId,
        data_type: &str,
        name: Option<&str>,
        default_value: Option<&str>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self
            .new_variable_in_session(session_id, data_type, name, default_value)
            .map(|variable| ("Add graph variable", vec![GraphCommand::CreateVariable { variable }]));
        self.commit_document_edit_in_session(session_id, edited)
    }

    /// Rename a variable. Fields that name it hold its id, so they follow.
    pub fn rename_graph_variable(
        &mut self,
        variable: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph document edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.rename_graph_variable_in_session(session_id, variable, name)
    }

    /// Rename a variable in `session_id`.
    pub fn rename_graph_variable_in_session(
        &mut self,
        session_id: GraphSessionId,
        variable: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self.session_variable(session_id, variable).and_then(|variable| {
            let name = name.trim();
            if name.is_empty() {
                return Err(GraphAuthoringError::InvalidEdit("a variable needs a name".to_string()));
            }
            Ok((
                "Rename graph variable",
                vec![GraphCommand::RenameVariable {
                    variable: variable.id,
                    name: name.to_string(),
                }],
            ))
        });
        self.commit_document_edit_in_session(session_id, edited)
    }

    /// Commit a variable's default from a control's text, or one `component`
    /// of a multi-component default.
    pub fn set_graph_variable_default_by_text(
        &mut self,
        variable: &str,
        component: Option<usize>,
        text: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph document edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.set_graph_variable_default_in_session(session_id, variable, component, Some(text))
    }

    /// Set or clear (`text = None`) a variable's default value in `session_id`.
    pub fn set_graph_variable_default_in_session(
        &mut self,
        session_id: GraphSessionId,
        variable: &str,
        component: Option<usize>,
        text: Option<&str>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self.session_variable(session_id, variable).and_then(|variable| {
            let value = match text {
                None => None,
                Some(text) => {
                    let current = variable
                        .default_value
                        .as_ref()
                        .or_else(|| {
                            let graph = self.session_document(session_id).ok()?;
                            self.graph()
                                .schemas
                                .get(&graph.domain.key)?
                                .variable_types
                                .iter()
                                .find(|offered| offered.data_type.key == variable.data_type.key)?
                                .default_value
                                .as_ref()
                        })
                        .ok_or_else(|| {
                            GraphAuthoringError::InvalidEdit(format!("variable '{}' holds no default", variable.name))
                        })?;
                    Some(parse_field(current, component, text)?)
                }
            };
            Ok((
                "Set graph variable default",
                vec![GraphCommand::SetVariableDefault {
                    variable: variable.id,
                    value,
                }],
            ))
        });
        self.commit_document_edit_in_session(session_id, edited)
    }

    /// Delete a variable and leave every field that named it naming nothing, as
    /// one Graph transaction.
    pub fn delete_graph_variable(&mut self, variable: &str) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph document edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.delete_graph_variable_in_session(session_id, variable)
    }

    /// Delete a variable in `session_id` and clear references to it atomically.
    pub fn delete_graph_variable_in_session(
        &mut self,
        session_id: GraphSessionId,
        variable: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edited = self.session_variable(session_id, variable).and_then(|variable| {
            let mut commands = forget_variable(self.session_document(session_id)?, variable.id);
            commands.push(GraphCommand::DeleteVariable { variable: variable.id });
            Ok(("Delete graph variable", commands))
        });
        self.commit_document_edit_in_session(session_id, edited)
    }

    fn commit_document_edit_in_session(
        &mut self,
        session_id: GraphSessionId,
        edited: DocumentEdit,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        match edited {
            Ok((label, commands)) => self.apply_graph_commands_in_session(session_id, label, commands),
            Err(error) => (self.report_graph_error("Graph document edit failed", error), None),
        }
    }
}

fn parse_field(current: &GraphValue, component: Option<usize>, text: &str) -> Result<GraphValue, GraphAuthoringError> {
    match component {
        Some(component) => parse_graph_value_component_text(current, component, text),
        None => parse_graph_value_text(current, text),
    }
}

/// `base`, or `base 2`, `base 3` and so on: the first no variable of `graph` holds.
fn unused_name(graph: &GraphDocument, base: &str) -> String {
    let taken = |name: &str| graph.variables.iter().any(|variable| variable.name == name);
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|number| format!("{base} {number}"))
        .find(|name| !taken(name))
        .expect("the document holds finitely many variables")
}

/// The commands that leave nothing in `graph` naming `variable`.
fn forget_variable(graph: &GraphDocument, variable: VariableId) -> Vec<GraphCommand> {
    let mut commands = Vec::new();
    for (setting, value) in &graph.settings {
        if let Some(value) = without_variable(value, variable) {
            commands.push(GraphCommand::SetGraphSetting {
                setting: setting.clone(),
                value: Some(value),
            });
        }
    }
    for node in &graph.nodes {
        for (property, value) in &node.properties {
            if let Some(value) = without_variable(value, variable) {
                commands.push(GraphCommand::SetNodeProperty {
                    node: node.id,
                    property: property.clone(),
                    value: Some(value),
                });
            }
        }
        for port in &node.ports {
            let value = port.default_value.as_ref();
            if let Some(value) = value.and_then(|value| without_variable(value, variable)) {
                commands.push(GraphCommand::SetPortDefault {
                    node: node.id,
                    port: port.id,
                    value: Some(value),
                });
            }
        }
    }
    for edge in &graph.edges {
        for (property, value) in &edge.properties {
            if let Some(value) = without_variable(value, variable) {
                commands.push(GraphCommand::SetEdgeProperty {
                    edge: edge.id,
                    property: property.clone(),
                    value: Some(value),
                });
            }
        }
    }
    commands
}

/// `value` with every reference to `variable` naming nothing, if it holds one.
fn without_variable(value: &GraphValue, variable: VariableId) -> Option<GraphValue> {
    match value {
        GraphValue::Variable(id) if *id == variable => Some(GraphValue::Variable(VariableId::NIL)),
        GraphValue::List(list) => {
            let mut list = list.clone();
            let mut found = false;
            for item in &mut list.values {
                if let Some(value) = without_variable(item, variable) {
                    *item = value;
                    found = true;
                }
            }
            found.then_some(GraphValue::List(list))
        }
        GraphValue::Map(map) => {
            let mut map = map.clone();
            let mut found = false;
            for item in map.values.values_mut() {
                if let Some(value) = without_variable(item, variable) {
                    *item = value;
                    found = true;
                }
            }
            found.then_some(GraphValue::Map(map))
        }
        _ => None,
    }
}
