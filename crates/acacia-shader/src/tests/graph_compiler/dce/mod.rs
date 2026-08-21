use super::*;
use crate::graph_compiler::ir::{EdgeIR, GraphIR, MasterType, NodeIR, NodeKind};

#[test]
fn keeps_only_connected_nodes() {
    // 1 -> 100(master); 2 and 3 are disconnected.
    let g = GraphIR {
        name: "t".into(),
        master_type: MasterType::Unlit,
        nodes: vec![
            NodeIR {
                id: 1,
                kind: NodeKind::ConstVec4([0.1, 0.1, 0.1, 1.0]),
            },
            NodeIR {
                id: 2,
                kind: NodeKind::ConstFloat(0.5),
            },
            NodeIR {
                id: 3,
                kind: NodeKind::ConstVec3([0.9, 0.9, 0.9]),
            },
            NodeIR {
                id: 100,
                kind: NodeKind::Master,
            },
        ],
        edges: vec![EdgeIR {
            source_node: 1,
            source_port: 0,
            target_node: 100,
            target_port: 0,
        }],
        properties: vec![],
    };
    let reachable = reachable_from_master(&g, 100);
    assert!(reachable.contains(&1));
    assert!(reachable.contains(&100));
    assert!(!reachable.contains(&2));
    assert!(!reachable.contains(&3));
}
