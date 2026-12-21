use super::*;

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    pub fn create_graph_node(&mut self, kind: &str, x: f32, y: f32) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph node create failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.create_graph_node_in_session(session_id, kind, x, y)
    }

    pub fn create_graph_node_in_session(
        &mut self,
        session_id: GraphSessionId,
        kind: &str,
        x: f32,
        y: f32,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        if !x.is_finite() || !y.is_finite() {
            return (
                self.report_graph_error(
                    "Graph node create failed",
                    GraphAuthoringError::InvalidEdit("node position must contain finite values".to_string()),
                ),
                None,
            );
        }
        let Some(session) = self.graph().session(session_id) else {
            return (
                self.report_graph_error(
                    "Graph node create failed",
                    GraphAuthoringError::UnknownSession(session_id),
                ),
                None,
            );
        };
        let document = session.source().graph();
        let schema = self.graph().schemas.get(&document.domain.key);
        let parent = session.region().and_then(|region| document.node(region));
        let order = self.next_child_order(document, parent);
        let node = match node_for_domain(schema, kind, [x, y], parent) {
            Ok(node) => GraphNode { order, ..node },
            Err(error) => {
                return (self.report_graph_error("Graph node create failed", error), None);
            }
        };
        let created_id = node.id;
        let result = self.apply_graph_commands_in_session(
            session_id,
            format!("Create Graph node {kind}"),
            vec![GraphCommand::CreateNode { node }],
        );
        if result.0.is_success() {
            let _ = self.select_graph_element_in_session(session_id, Some(GraphElementId::Node(created_id)), false);
        }
        result
    }

    pub fn move_graph_node(&mut self, id: &str, x: f32, y: f32) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph node move failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.move_graph_node_in_session(session_id, id, x, y)
    }

    pub fn move_graph_node_in_session(
        &mut self,
        session_id: GraphSessionId,
        id: &str,
        x: f32,
        y: f32,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match id.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph node move failed",
                        GraphAuthoringError::InvalidElementId(id.to_string()),
                    ),
                    None,
                );
            }
        };
        if !x.is_finite() || !y.is_finite() {
            return (
                self.report_graph_error(
                    "Graph node move failed",
                    GraphAuthoringError::InvalidEdit("node position must contain finite values".to_string()),
                ),
                None,
            );
        }
        let positions = BTreeMap::from([(node, [x, y])]);
        let mut commands = vec![GraphCommand::MoveNodes { positions }];
        commands.extend(self.reorder_after_move_in_session(session_id, node, y));
        self.apply_graph_commands_in_session(session_id, format!("Move Graph node {node}"), commands)
    }
}
/// A new node of `kind` inside `parent`: one the domain's schema declares, with
/// its ports and defaults, or for a domain no editor declares, a bare node.
fn node_for_domain(
    schema: Option<&acacia_graph::GraphSchema>,
    kind: &str,
    position: [f32; 2],
    parent: Option<&GraphNode>,
) -> Result<GraphNode, GraphAuthoringError> {
    if kind.trim().is_empty() {
        return Err(GraphAuthoringError::InvalidEdit(
            "node kind cannot be empty".to_string(),
        ));
    }
    let kind = descriptor(kind).map_err(|error| {
        GraphAuthoringError::InvalidEdit(format!("'{kind}' is not a valid node descriptor key: {error}"))
    })?;
    let Some(schema) = schema else {
        return Ok(GraphNode {
            id: NodeId::new(),
            kind,
            kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
            position,
            authored_size: None,
            parent: parent.map(|parent| parent.id),
            order: None,
            properties: Default::default(),
            ports: Vec::new(),
            extensions: Default::default(),
        });
    };
    let declared = schema.node_kind(&kind.key).ok_or_else(|| {
        GraphAuthoringError::InvalidEdit(format!(
            "'{}' is not a node kind of the '{}' graph domain",
            kind.key, schema.domain.key
        ))
    })?;
    declared
        .instantiate(position, parent)
        .map_err(|error| GraphAuthoringError::InvalidEdit(error.to_string()))
}
