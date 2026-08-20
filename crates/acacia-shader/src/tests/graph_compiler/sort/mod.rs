use super::*;
use crate::graph_compiler::ir::{EdgeIR, GraphIR, MasterType, NodeIR, NodeKind};

fn node(id: NodeId) -> NodeIR {
    NodeIR {
        id,
        kind: NodeKind::ConstFloat(0.0),
    }
}

fn edge(s: NodeId, t: NodeId) -> EdgeIR {
    EdgeIR {
        source_node: s,
        source_port: 0,
        target_node: t,
        target_port: 0,
    }
}

fn graph(nodes: Vec<NodeIR>, edges: Vec<EdgeIR>) -> GraphIR {
    GraphIR {
        name: "t".into(),
        master_type: MasterType::Unlit,
        nodes,
        edges,
        properties: vec![],
    }
}

#[test]
fn orders_inputs_before_consumers() {
    // 1 -> 2 -> 3
    let g = graph(
        vec![node(1), node(2), node(3)],
        vec![edge(1, 2), edge(2, 3)],
    );
    let order = topological_sort(&g).expect("acyclic");
    let pos = |id: NodeId| order.iter().position(|&x| x == id).unwrap();
    assert!(pos(1) < pos(2));
    assert!(pos(2) < pos(3));
}

#[test]
fn detects_cycle() {
    // 1 -> 2 -> 3 -> 1
    let g = graph(
        vec![node(1), node(2), node(3)],
        vec![edge(1, 2), edge(2, 3), edge(3, 1)],
    );
    assert!(matches!(
        topological_sort(&g),
        Err(CompileError::CycleDetected)
    ));
}

#[test]
fn rejects_edge_to_unknown_node() {
    let g = graph(vec![node(1)], vec![edge(1, 999)]);
    assert!(matches!(
        topological_sort(&g),
        Err(CompileError::UnknownNode(999))
    ));
}

#[test]
fn is_deterministic() {
    let g = graph(
        vec![node(1), node(2), node(3), node(4)],
        vec![edge(1, 4), edge(2, 4), edge(3, 4)],
    );
    let a = topological_sort(&g).unwrap();
    let b = topological_sort(&g).unwrap();
    assert_eq!(a, b);
}
