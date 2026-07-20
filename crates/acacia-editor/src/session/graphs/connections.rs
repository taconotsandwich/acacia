use super::*;

impl EditorSession {
    pub fn connect_graph_ports(
        &mut self,
        from: &str,
        to: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let from = match from.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph connection failed",
                        GraphAuthoringError::InvalidElementId(from.to_string()),
                    ),
                    None,
                )
            }
        };
        let to = match to.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph connection failed",
                        GraphAuthoringError::InvalidElementId(to.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph.session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let graph = session.source().graph();
        let Some((from_node, from_port)) = graph.port(from) else {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::InvalidElementId(from.to_string()),
                ),
                None,
            );
        };
        let Some((to_node, to_port)) = graph.port(to) else {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::InvalidElementId(to.to_string()),
                ),
                None,
            );
        };
        let (output_node, output_port, input_node, input_port) =
            match (from_port.direction, to_port.direction) {
                (PortDirection::Output, PortDirection::Input) => {
                    (from_node.id, from_port, to_node.id, to_port)
                }
                (PortDirection::Input, PortDirection::Output) => {
                    (to_node.id, to_port, from_node.id, from_port)
                }
                _ => {
                    return (
                        self.report_graph_error(
                            "Graph connection failed",
                            GraphAuthoringError::InvalidEdit(
                                "a connection requires one input and one output port".to_string(),
                            ),
                        ),
                        None,
                    )
                }
            };
        if output_port.data_type != input_port.data_type {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::InvalidEdit(format!(
                        "port types '{}' and '{}' are not compatible",
                        output_port.data_type.key, input_port.data_type.key
                    )),
                ),
                None,
            );
        }
        let edge_kind = graph
            .edges
            .first()
            .map(|edge| edge.kind.clone())
            .unwrap_or_else(|| {
                let key = if graph.domain.key.as_str() == "acacia.shader" {
                    "acacia.shader.edge.value".to_string()
                } else {
                    format!("{}.edge.value", graph.domain.key)
                };
                descriptor(&key).expect("derived Graph edge descriptor is valid")
            });
        let edge = GraphEdge {
            id: EdgeId::new(),
            kind: edge_kind,
            from: GraphEndpoint {
                node: output_node,
                port: Some(output_port.id),
            },
            to: GraphEndpoint {
                node: input_node,
                port: Some(input_port.id),
            },
            order: None,
            properties: Default::default(),
            extensions: Default::default(),
        };
        let command = if input_port.capacity == PortCapacity::Single {
            GraphCommand::ReplaceConnection { edge }
        } else {
            GraphCommand::Connect { edge }
        };
        self.apply_graph_commands("Connect Graph ports", vec![command])
    }

    pub fn disconnect_graph_edge(
        &mut self,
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
                )
            }
        };
        self.apply_graph_commands(
            "Disconnect Graph edge",
            vec![GraphCommand::Disconnect { edge }],
        )
    }

    /// Disconnect every edge incident to any port of `node_id` in one
    /// transaction, so a single undo restores the whole fan. Edges that do not
    /// touch the node are left alone; disconnecting a node with no edges is a
    /// no-op rather than an error.
    pub fn disconnect_graph_node_edges(
        &mut self,
        node_id: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node_id.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(node_id.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph.session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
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
    pub fn disconnect_graph_port_edges(
        &mut self,
        port_id: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let port = match port_id.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(port_id.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph.session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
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
