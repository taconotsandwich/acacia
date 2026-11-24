//! The node that stands where an inlined subgraph's interface was: it passes
//! its input on converted to the interface port's type, as the subgraph's
//! own graph sees it. Only inlining makes these; no palette offers one.

use acacia_core::PortDirection;
use acacia_graph::{GraphDiagnostic, GraphElementId, GraphNode};

use super::nodes::{NodeCategory, NodePlan};
use super::ports::port_type;
use crate::graph_compiler::{NodeKind, PortType};

pub(in crate::graph_authoring) const NODE_BOUNDARY: &str = "acacia.shader.node.subgraph.boundary";
pub(in crate::graph_authoring) const PORT_BOUNDARY_INPUT: &str = "acacia.shader.port.subgraph.boundary.input";
pub(in crate::graph_authoring) const PORT_BOUNDARY_OUTPUT: &str = "acacia.shader.port.subgraph.boundary.output";

/// The plan of a boundary node, typed by its output port, or `None` for any
/// other kind.
pub(super) fn plan_node(node: &GraphNode) -> Option<Result<NodePlan, Box<GraphDiagnostic>>> {
    if node.kind.key.as_str() != NODE_BOUNDARY {
        return None;
    }
    let ty = node
        .ports
        .iter()
        .find(|port| port.direction == PortDirection::Output)
        .and_then(|port| port_type(&port.data_type))
        .filter(|ty| {
            matches!(
                ty,
                PortType::Float
                    | PortType::Vec2
                    | PortType::Vec3
                    | PortType::Vec4
                    | PortType::Color
                    | PortType::Int
                    | PortType::UInt
                    | PortType::Bool
            )
        });
    Some(match ty {
        Some(ty) => Ok(NodePlan {
            kind: NodeKind::Convert(ty),
            category: NodeCategory::Boundary(ty),
            master: None,
        }),
        None => Err(Box::new(
            GraphDiagnostic::error(
                "shader.subgraph_port",
                "a subgraph interface port must have a value type",
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    })
}
