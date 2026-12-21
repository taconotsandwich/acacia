use super::*;
use acacia_graph::{ConnectionDecision, ConnectionEnd, DescriptorRef, GraphDocument};

/// A connection the open Graph's domain allowed.
struct GraphConnection {
    output: GraphEndpoint,
    input: GraphEndpoint,
    /// The output's data type, which picks the edge kind.
    data_type: DescriptorRef,
    /// The input takes one edge, so this one replaces any it has.
    replace: bool,
}

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Drag targets reuse connection validation.
    pub fn graph_ports_can_connect(&self, from: &str, to: &str) -> bool {
        !self.graph_connectable_ports(from, &[to.to_string()]).is_empty()
    }

    /// The `candidates` a wire from `from` may end on, asking the domain
    /// about all of them at once.
    pub fn graph_connectable_ports(&self, from: &str, candidates: &[String]) -> Vec<String> {
        let Some(session) = self.graph().active_session() else {
            return Vec::new();
        };
        let graph = session.source().graph();
        let ends: Vec<_> = candidates
            .iter()
            .filter_map(|to| Some((to, oriented_ends(graph, from, to).ok()?)))
            .collect();
        let proposals: Vec<_> = ends
            .iter()
            .map(|(_, (output, input))| GraphConnectionProposal {
                output: *output,
                input: *input,
            })
            .collect();
        self.graph()
            .schemas
            .decide(graph, &proposals)
            .into_iter()
            .zip(&ends)
            .filter(|(decision, _)| *decision == ConnectionDecision::Allowed)
            .map(|(_, (to, _))| to.to_string())
            .collect()
    }

    fn graph_connection_in_session(
        &self,
        session_id: GraphSessionId,
        from: &str,
        to: &str,
    ) -> Result<GraphConnection, GraphAuthoringError> {
        let session = self
            .graph()
            .session(session_id)
            .ok_or(GraphAuthoringError::UnknownSession(session_id))?;
        let graph = session.source().graph();
        let (output, input) = oriented_ends(graph, from, to)?;
        let proposal = GraphConnectionProposal { output, input };
        match self.graph().schemas.decide(graph, &[proposal]).pop() {
            Some(ConnectionDecision::Allowed) => Ok(GraphConnection {
                output: GraphEndpoint {
                    node: output.node.id,
                    port: Some(output.port.id),
                },
                input: GraphEndpoint {
                    node: input.node.id,
                    port: Some(input.port.id),
                },
                data_type: output.port.data_type.clone(),
                replace: input.port.capacity == PortCapacity::Single,
            }),
            Some(ConnectionDecision::Rejected { message, .. }) => Err(GraphAuthoringError::InvalidEdit(message)),
            None => Err(GraphAuthoringError::InvalidEdit(
                "the connection was not decided".into(),
            )),
        }
    }

    /// What a new edge of `kind` starts with: the defaults its schema declares.
    fn new_edge_properties_in_session(
        &self,
        session_id: GraphSessionId,
        kind: &DescriptorRef,
    ) -> acacia_graph::PropertyMap {
        let declared = self.graph().session(session_id).and_then(|session| {
            self.graph()
                .schemas
                .get(&session.source().graph().domain.key)?
                .edge_kind(&kind.key)
        });
        declared.map_or_else(Default::default, |kind| kind.default_properties())
    }

    /// The edge kind the domain's schema names for ports of `data_type`. A
    /// domain no editor declares reuses the kind its edges have, else
    /// `<domain>.edge.value`.
    fn graph_edge_kind_in_session(
        &self,
        session_id: GraphSessionId,
        data_type: &DescriptorRef,
    ) -> Result<DescriptorRef, GraphAuthoringError> {
        let graph = self
            .graph()
            .session(session_id)
            .ok_or(GraphAuthoringError::UnknownSession(session_id))?
            .source()
            .graph();
        if let Some(schema) = self.graph().schemas.get(&graph.domain.key) {
            return schema
                .edge_kind_for(data_type)
                .map(|edge| edge.reference.clone())
                .ok_or_else(|| {
                    GraphAuthoringError::InvalidEdit(format!(
                        "the '{}' graph domain has no edge kind for '{}'",
                        graph.domain.key, data_type.key
                    ))
                });
        }
        Ok(match graph.edges.first() {
            Some(edge) => edge.kind.clone(),
            None => {
                descriptor(&format!("{}.edge.value", graph.domain.key)).expect("derived Graph edge descriptor is valid")
            }
        })
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    pub fn connect_graph_ports(&mut self, from: &str, to: &str) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph connection failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.connect_graph_ports_in_session(session_id, from, to)
    }

    pub fn connect_graph_ports_in_session(
        &mut self,
        session_id: GraphSessionId,
        from: &str,
        to: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let connection = match self.graph_connection_in_session(session_id, from, to) {
            Ok(connection) => connection,
            Err(error) => {
                return (self.report_graph_error("Graph connection failed", error), None);
            }
        };
        let edge_kind = match self.graph_edge_kind_in_session(session_id, &connection.data_type) {
            Ok(edge_kind) => edge_kind,
            Err(error) => {
                return (self.report_graph_error("Graph connection failed", error), None);
            }
        };
        let edge = GraphEdge {
            id: EdgeId::new(),
            properties: self.new_edge_properties_in_session(session_id, &edge_kind),
            kind: edge_kind,
            from: connection.output,
            to: connection.input,
            order: None,
            extensions: Default::default(),
        };
        let command = if connection.replace {
            GraphCommand::ReplaceConnection { edge }
        } else {
            GraphCommand::Connect { edge }
        };
        self.apply_graph_commands_in_session(session_id, "Connect Graph ports", vec![command])
    }

    pub fn disconnect_graph_edge(&mut self, id: &str) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph disconnect failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.disconnect_graph_edge_in_session(session_id, id)
    }

    pub fn disconnect_graph_edge_in_session(
        &mut self,
        session_id: GraphSessionId,
        id: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edge = match id.parse::<EdgeId>() {
            Ok(edge) => edge,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(id.to_string()),
                    ),
                    None,
                );
            }
        };
        self.apply_graph_commands_in_session(
            session_id,
            "Disconnect Graph edge",
            vec![GraphCommand::Disconnect { edge }],
        )
    }

    /// Disconnect every edge incident to any port of `node_id` in one
    /// transaction, so a single undo restores the whole fan. Edges that do not
    /// touch the node are left alone; disconnecting a node with no edges is a
    /// no-op rather than an error.
    pub fn disconnect_graph_node_edges(&mut self, node_id: &str) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node_id.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(node_id.to_string()),
                    ),
                    None,
                );
            }
        };
        let Some(session) = self.graph().active_session() else {
            return (
                self.report_graph_error("Graph disconnect failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let graph = session.source().graph();
        if graph.node(node).is_none() {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::InvalidElementId(node.to_string()),
                ),
                None,
            );
        }
        let commands: Vec<GraphCommand> = graph
            .edges
            .iter()
            .filter(|edge| edge.from.node == node || edge.to.node == node)
            .map(|edge| GraphCommand::Disconnect { edge: edge.id })
            .collect();
        if commands.is_empty() {
            return (
                EditorCommandResult::no_op(
                    "No edges are connected to the node.",
                    "graph",
                    GRAPH_REFRESH_HINTS.to_vec(),
                ),
                None,
            );
        }
        self.apply_graph_commands("Disconnect Graph node edges", commands)
    }

    /// Disconnect every edge incident to `port_id` in one transaction, so a
    /// single undo restores them all. Edges on other ports are left alone;
    /// disconnecting a port with no edges is a no-op rather than an error.
    pub fn disconnect_graph_port_edges(&mut self, port_id: &str) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let port = match port_id.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(port_id.to_string()),
                    ),
                    None,
                );
            }
        };
        let Some(session) = self.graph().active_session() else {
            return (
                self.report_graph_error("Graph disconnect failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let graph = session.source().graph();
        if graph.port(port).is_none() {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::InvalidElementId(port.to_string()),
                ),
                None,
            );
        }
        let commands: Vec<GraphCommand> = graph
            .edges
            .iter()
            .filter(|edge| edge.from.port == Some(port) || edge.to.port == Some(port))
            .map(|edge| GraphCommand::Disconnect { edge: edge.id })
            .collect();
        if commands.is_empty() {
            return (
                EditorCommandResult::no_op(
                    "No edges are connected to the port.",
                    "graph",
                    GRAPH_REFRESH_HINTS.to_vec(),
                ),
                None,
            );
        }
        self.apply_graph_commands("Disconnect Graph port edges", commands)
    }
}

/// The ports `from` and `to` name, as an output and an input: the shape every
/// connection has before its domain decides on it.
fn oriented_ends<'a>(
    graph: &'a GraphDocument,
    from: &str,
    to: &str,
) -> Result<(ConnectionEnd<'a>, ConnectionEnd<'a>), GraphAuthoringError> {
    let end = |id: &str| {
        let port = id
            .parse::<PortId>()
            .map_err(|_| GraphAuthoringError::InvalidElementId(id.into()))?;
        graph
            .port(port)
            .map(|(node, port)| ConnectionEnd { node, port })
            .ok_or_else(|| GraphAuthoringError::InvalidElementId(port.to_string()))
    };
    let (from, to) = (end(from)?, end(to)?);
    match (from.port.direction, to.port.direction) {
        (PortDirection::Output, PortDirection::Input) => Ok((from, to)),
        (PortDirection::Input, PortDirection::Output) => Ok((to, from)),
        _ => Err(GraphAuthoringError::InvalidEdit(
            "a connection requires one input and one output port".into(),
        )),
    }
}
