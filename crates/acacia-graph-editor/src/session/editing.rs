use super::*;

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Apply a batch as one Graph transaction and one exact-byte editor history
    /// entry in the active session.
    pub fn apply_graph_commands(
        &mut self,
        label: impl Into<String>,
        commands: Vec<GraphCommand>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.apply_graph_commands_in_session(session_id, label, commands)
    }

    /// Apply a batch as one Graph transaction and one exact-byte editor history
    /// entry in `session_id`.
    pub fn apply_graph_commands_in_session(
        &mut self,
        session_id: GraphSessionId,
        label: impl Into<String>,
        commands: Vec<GraphCommand>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let label = label.into();
        if label.trim().is_empty() {
            return (
                self.report_graph_error(
                    "Graph edit failed",
                    GraphAuthoringError::InvalidEdit("transaction label cannot be empty".to_string()),
                ),
                None,
            );
        }

        let Some(session) = self.graph().session(session_id) else {
            return (
                self.report_graph_error("Graph edit failed", GraphAuthoringError::UnknownSession(session_id)),
                None,
            );
        };
        let asset_id = session.asset_id();
        let source_path = session.source_path().to_path_buf();
        let source_bytes = session.source().source_bytes().to_vec();
        let revision = session.revision();
        let document = session.source().graph().clone();

        let mut transaction = match GraphTransaction::begin(&document, revision, label, CoalesceKey::none()) {
            Ok(transaction) => transaction,
            Err(error) => {
                return (self.report_graph_error("Graph edit failed", error.into()), None);
            }
        };
        let command_outcomes = match transaction.apply_all(commands) {
            Ok(outcomes) => outcomes,
            Err(error) => {
                return (self.report_graph_error("Graph edit failed", error.into()), None);
            }
        };
        let commit = match transaction.commit() {
            Ok(commit) => commit,
            Err(GraphTransactionError::NoChanges) => {
                return (
                    EditorCommandResult::no_op("Graph edit made no changes.", "graph", GRAPH_REFRESH_HINTS.to_vec()),
                    None,
                );
            }
            Err(error) => {
                return (self.report_graph_error("Graph edit failed", error.into()), None);
            }
        };

        let committed = match self.editor_mut().edit_context().project(|service, state| {
            project::commit_graph_edit_journaled(
                service,
                state,
                asset_id,
                &source_path,
                &source_bytes,
                commit.transaction,
                commit.label.clone(),
                commit.after(),
            )
        }) {
            Ok(committed) => committed,
            Err(error) => return (self.report_graph_error("Graph edit failed", error), None),
        };

        let transaction_id = committed.operation.transaction_id;
        let import_state = committed.import_state.clone();
        self.editor_mut().edit_context().record(committed.operation);
        if let Some(session) = self.graph_mut().session_mut(session_id) {
            session.replace_source(
                source_path,
                committed.source,
                commit.revision_after,
                import_state.clone(),
            );
        }
        self.refresh_session_diagnostics(session_id);
        let outcome = GraphEditOutcome::from_command_outcomes(
            transaction_id,
            commit.revision_after,
            &command_outcomes,
            import_state.clone(),
        );

        let message = match &import_state {
            GraphImportState::Failed(error) => {
                let message = format!(
                    "Saved Graph source, but runtime import failed; any last-good artifact was retained: {error}"
                );
                self.editor_mut().edit_context().state().report_warn(&message, "graph");
                message
            }
            GraphImportState::Imported | GraphImportState::NotAttempted => {
                format!("Committed Graph edit {}.", commit.label)
            }
        };
        (
            EditorCommandResult::succeeded(message, "graph", GRAPH_REFRESH_HINTS.to_vec()),
            Some(outcome),
        )
    }

    pub fn move_graph_nodes(
        &mut self,
        label: impl Into<String>,
        positions: BTreeMap<NodeId, [f32; 2]>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands(label, vec![GraphCommand::MoveNodes { positions }])
    }

    /// Delete `elements`, and every node inside a node among them, as one edit.
    pub fn delete_graph_elements(
        &mut self,
        elements: Vec<GraphElementId>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.delete_graph_elements_in_session(session_id, elements)
    }

    pub fn delete_graph_elements_in_session(
        &mut self,
        session_id: GraphSessionId,
        elements: Vec<GraphElementId>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let elements = match self.graph().session(session_id) {
            Some(session) => {
                let graph = session.source().graph();
                let mut expanded = BTreeSet::new();
                for element in elements {
                    expanded.insert(element);
                    if let GraphElementId::Node(id) = element {
                        expanded.extend(graph.subtree(id).into_iter().map(GraphElementId::Node));
                    }
                }
                expanded.into_iter().collect()
            }
            None => elements,
        };
        self.apply_graph_commands_in_session(
            session_id,
            "Delete Graph elements",
            vec![GraphCommand::DeleteElements { elements }],
        )
    }

    pub fn set_graph_node_property(
        &mut self,
        node: NodeId,
        property: DescriptorKey,
        value: Option<GraphValue>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands(
            "Set Graph node property",
            vec![GraphCommand::SetNodeProperty { node, property, value }],
        )
    }

    pub fn set_graph_node_property_in_session(
        &mut self,
        session_id: GraphSessionId,
        node: NodeId,
        property: DescriptorKey,
        value: Option<GraphValue>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands_in_session(
            session_id,
            "Set Graph node property",
            vec![GraphCommand::SetNodeProperty { node, property, value }],
        )
    }

    /// Parse a control value according to the property's existing GraphValue
    /// variant, then commit it through the normal authored transaction. This is
    /// the explicit bridge used by arbitrary HTML controls; DOM state is never
    /// treated as source-of-truth or serialized implicitly.
    pub fn set_graph_node_property_by_text(
        &mut self,
        node: &str,
        property: &str,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph property edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.set_graph_node_property_by_text_in_session(session_id, node, property, value)
    }

    pub fn set_graph_node_property_by_text_in_session(
        &mut self,
        session_id: GraphSessionId,
        node: &str,
        property: &str,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidElementId(node.to_string()),
                    ),
                    None,
                );
            }
        };
        let property = match DescriptorKey::new(property) {
            Ok(property) => property,
            Err(error) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidEdit(error.to_string()),
                    ),
                    None,
                );
            }
        };
        let Some(session) = self.graph().session(session_id) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::UnknownSession(session_id),
                ),
                None,
            );
        };
        let graph = session.source().graph();
        let Some(node_model) = graph.node(node) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidElementId(node.to_string()),
                ),
                None,
            );
        };
        let Some(current) = self.graph().schemas.field_value(graph, node_model, &property) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidEdit(format!("node {node} has no authored property '{property}'")),
                ),
                None,
            );
        };
        let unsets = value.trim().is_empty()
            && self
                .graph()
                .schemas
                .declared_property(graph, node_model, &property)
                .is_some_and(|declared| empty_text_unsets(declared, &current));
        if unsets {
            return self.set_graph_node_property_in_session(session_id, node, property, None);
        }
        let parsed = match parse_graph_value_text(&current, value) {
            Ok(value) => value,
            Err(error) => {
                return (self.report_graph_error("Graph property edit failed", error), None);
            }
        };
        self.set_graph_node_property_in_session(session_id, node, property, Some(parsed))
    }

    /// Commit a single component of a multi-component property (vector/color/rect)
    /// from a control's text. The current `GraphValue` supplies the other
    /// components unchanged; only `component` is replaced with the parsed number,
    /// and the whole updated value commits through the same `SetNodeProperty`
    /// transaction as `set_graph_node_property_by_text` (so undo reverts the whole
    /// set from the file-level journal). Bad node/property, an out-of-range
    /// component, a scalar property, or unparseable text fail exactly as the
    /// whole-value by-text setter fails.
    pub fn set_graph_node_property_component_by_text(
        &mut self,
        node: &str,
        property: &str,
        component: usize,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidElementId(node.to_string()),
                    ),
                    None,
                );
            }
        };
        let property = match DescriptorKey::new(property) {
            Ok(property) => property,
            Err(error) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidEdit(error.to_string()),
                    ),
                    None,
                );
            }
        };
        let Some(session) = self.graph().active_session() else {
            return (
                self.report_graph_error("Graph property edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let graph = session.source().graph();
        let Some(node_model) = graph.node(node) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidElementId(node.to_string()),
                ),
                None,
            );
        };
        let Some(current) = self.graph().schemas.field_value(graph, node_model, &property) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidEdit(format!("node {node} has no authored property '{property}'")),
                ),
                None,
            );
        };
        let parsed = match parse_graph_value_component_text(&current, component, value) {
            Ok(value) => value,
            Err(error) => {
                return (self.report_graph_error("Graph property edit failed", error), None);
            }
        };
        self.set_graph_node_property(node, property, Some(parsed))
    }

    pub fn connect_graph_edge(&mut self, edge: GraphEdge) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands("Connect Graph edge", vec![GraphCommand::Connect { edge }])
    }
}
pub(super) fn parse_element_id(kind: &str, id: &str) -> Result<GraphElementId, GraphAuthoringError> {
    let invalid = || GraphAuthoringError::InvalidElementId(format!("{kind}:{id}"));
    match kind.trim().to_ascii_lowercase().as_str() {
        "node" => id.parse().map(GraphElementId::Node).map_err(|_| invalid()),
        "port" => id.parse().map(GraphElementId::Port).map_err(|_| invalid()),
        "edge" | "wire" => id.parse().map(GraphElementId::Edge).map_err(|_| invalid()),
        "variable" => id.parse().map(GraphElementId::Variable).map_err(|_| invalid()),
        "group" => id.parse().map(GraphElementId::Group).map_err(|_| invalid()),
        "note" => id.parse().map(GraphElementId::Note).map_err(|_| invalid()),
        _ => Err(invalid()),
    }
}

/// Whether empty text returns a declared property to unset instead of parsing as
/// a value: a reference then names nothing, and a field edited from its blank
/// goes back to it.
pub(super) fn empty_text_unsets(declared: &acacia_graph::PropertyDescriptor, current: &GraphValue) -> bool {
    current.is_reference() || (declared.default_value.is_none() && declared.blank.is_some())
}

pub(super) fn parse_graph_value_text(current: &GraphValue, text: &str) -> Result<GraphValue, GraphAuthoringError> {
    let invalid = |expected: &str| GraphAuthoringError::InvalidEdit(format!("'{text}' is not a valid {expected}"));
    let parsed = match current {
        GraphValue::Bool(_) => GraphValue::Bool(match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => true,
            "false" | "0" | "off" | "no" => false,
            _ => return Err(invalid("boolean")),
        }),
        GraphValue::I64(_) => GraphValue::I64(text.trim().parse().map_err(|_| invalid("i64"))?),
        GraphValue::U64(_) => GraphValue::U64(text.trim().parse().map_err(|_| invalid("u64"))?),
        GraphValue::F64(_) => GraphValue::F64(text.trim().parse().map_err(|_| invalid("finite number"))?),
        GraphValue::String(_) => GraphValue::String(text.to_string()),
        GraphValue::Enum(_) => {
            GraphValue::Enum(DescriptorKey::new(text.trim()).map_err(|_| invalid("descriptor key"))?)
        }
        GraphValue::Flags(_) => GraphValue::Flags(
            text.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(|item| DescriptorKey::new(item).map_err(|_| invalid("descriptor key list")))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GraphValue::Vec2(_) => GraphValue::Vec2(parse_number_array::<2>(text)?),
        GraphValue::Vec3(_) => GraphValue::Vec3(parse_number_array::<3>(text)?),
        GraphValue::Vec4(_) => GraphValue::Vec4(parse_number_array::<4>(text)?),
        GraphValue::Color(_) => GraphValue::Color(parse_number_array::<4>(text)?),
        GraphValue::Rect(_) => GraphValue::Rect(parse_number_array::<4>(text)?),
        // A list element or a property no schema declares cannot go unset, so
        // empty text, a picker's None entry, leaves the reference naming nothing.
        GraphValue::Asset(asset) => GraphValue::Asset(acacia_graph::GraphAssetValue {
            asset: match text.trim() {
                "" => acacia_core::AssetId::NIL,
                id => id.parse().map_err(|_| invalid("asset UUID"))?,
            },
            expected: asset.expected.clone(),
        }),
        GraphValue::Graph(_) => GraphValue::Graph(text.trim().parse().map_err(|_| invalid("Graph UUID"))?),
        GraphValue::Node(_) => GraphValue::Node(text.trim().parse().map_err(|_| invalid("node UUID"))?),
        GraphValue::Variable(_) => GraphValue::Variable(match text.trim() {
            "" => acacia_graph::VariableId::NIL,
            id => id.parse().map_err(|_| invalid("variable UUID"))?,
        }),
        GraphValue::Opaque(_) => {
            let table = toml::from_str::<toml::Table>(&format!("value = {text}")).map_err(|_| invalid("TOML value"))?;
            GraphValue::Opaque(table.get("value").cloned().ok_or_else(|| invalid("TOML value"))?)
        }
        GraphValue::List(_) | GraphValue::Map(_) => {
            return Err(GraphAuthoringError::InvalidEdit(
                "list and map properties require a structured Graph editor control".to_string(),
            ));
        }
    };
    if !parsed.is_finite() {
        return Err(invalid("finite value"));
    }
    Ok(parsed)
}

/// Parse `text` as a single finite number and splice it into `component` of a
/// multi-component `current` value, leaving the other components untouched. The
/// number is parsed exactly like one token of `parse_number_array` (trimmed,
/// `f64`). Scalar/string/bool properties (no editable components) and an
/// out-of-range component index both fail with an `InvalidEdit`.
pub(super) fn parse_graph_value_component_text(
    current: &GraphValue,
    component: usize,
    text: &str,
) -> Result<GraphValue, GraphAuthoringError> {
    let parsed = text
        .trim()
        .parse::<f64>()
        .map_err(|_| GraphAuthoringError::InvalidEdit(format!("'{text}' is not a valid finite number")))?;
    let updated = match current {
        GraphValue::Vec2(value) => GraphValue::Vec2(replace_component(value, component, parsed)?),
        GraphValue::Vec3(value) => GraphValue::Vec3(replace_component(value, component, parsed)?),
        GraphValue::Vec4(value) => GraphValue::Vec4(replace_component(value, component, parsed)?),
        GraphValue::Color(value) => GraphValue::Color(replace_component(value, component, parsed)?),
        GraphValue::Rect(value) => GraphValue::Rect(replace_component(value, component, parsed)?),
        _ => {
            return Err(GraphAuthoringError::InvalidEdit(
                "property has no editable components".to_string(),
            ));
        }
    };
    if !updated.is_finite() {
        return Err(GraphAuthoringError::InvalidEdit(format!(
            "'{text}' is not a valid finite value"
        )));
    }
    Ok(updated)
}

fn replace_component<const N: usize>(
    current: &[f64; N],
    component: usize,
    value: f64,
) -> Result<[f64; N], GraphAuthoringError> {
    if component >= N {
        return Err(GraphAuthoringError::InvalidEdit(format!(
            "component index {component} is out of range for a {N}-component value"
        )));
    }
    let mut updated = *current;
    updated[component] = value;
    Ok(updated)
}

fn parse_number_array<const N: usize>(text: &str) -> Result<[f64; N], GraphAuthoringError> {
    let trimmed = text.trim().trim_start_matches('[').trim_end_matches(']');
    let values = trimmed
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| item.parse::<f64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            GraphAuthoringError::InvalidEdit(format!("'{text}' is not a comma-separated {N}-component number"))
        })?;
    values.try_into().map_err(|values: Vec<f64>| {
        GraphAuthoringError::InvalidEdit(format!("'{text}' has {} components; expected {N}", values.len()))
    })
}
