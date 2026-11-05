use super::*;

fn node(id: NodeId, kind: NodeKind) -> NodeIR {
    NodeIR { id, kind }
}

fn edge(source_node: NodeId, target_node: NodeId, target_port: u32) -> EdgeIR {
    EdgeIR {
        source_node,
        source_port: 0,
        target_node,
        target_port,
    }
}

fn graph(master_type: MasterType, nodes: Vec<NodeIR>, edges: Vec<EdgeIR>) -> GraphIR {
    GraphIR {
        name: "CompilerSeam".into(),
        master_type,
        nodes,
        edges,
        properties: vec![],
    }
}

#[test]
fn emits_naga_valid_unlit_and_pbr_outputs() {
    let unlit = graph(
        MasterType::Unlit,
        vec![
            node(1, NodeKind::ConstVec4([0.2, 0.4, 0.6, 1.0])),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 100, 0)],
    );
    let unlit = compile_graph(&unlit, &BTreeSet::new()).expect("unlit graph");
    assert_eq!(unlit.master, MasterType::Unlit);
    assert!(
        unlit
            .wgsl
            .contains("fn fs_main(in: VertexOutput) -> @location(0) vec4<f32>")
    );

    let pbr = graph(
        MasterType::Pbr,
        vec![
            node(1, NodeKind::ConstVec3([0.2, 0.4, 0.6])),
            node(2, NodeKind::ConstFloat(0.75)),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 100, 0), edge(2, 100, 3)],
    );
    let pbr = compile_graph(&pbr, &BTreeSet::new()).expect("PBR graph");
    assert_eq!(pbr.master, MasterType::Pbr);
    assert!(pbr.wgsl.contains("struct GBufferOutput"));
    assert!(
        pbr.wgsl
            .contains("fn fs_main(in: VertexOutput) -> GBufferOutput")
    );
    assert!(pbr.wgsl.contains("out.metallic_roughness"));
}

#[test]
fn lowering_is_stable_across_ir_declaration_order() {
    let nodes = vec![
        node(1, NodeKind::ConstFloat(0.25)),
        node(2, NodeKind::ConstFloat(0.5)),
        node(3, NodeKind::Add),
        node(100, NodeKind::Master),
    ];
    let edges = vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 100, 0)];
    let ordered = graph(MasterType::Unlit, nodes.clone(), edges.clone());
    let shuffled = graph(
        MasterType::Unlit,
        nodes.into_iter().rev().collect(),
        edges.into_iter().rev().collect(),
    );

    let a = compile_graph(&ordered, &BTreeSet::new()).expect("ordered graph");
    let b = compile_graph(&shuffled, &BTreeSet::new()).expect("shuffled graph");

    assert_eq!(a.wgsl, b.wgsl);
    assert_eq!(a.layout, b.layout);
    assert_eq!(a.warnings, b.warnings);
}
