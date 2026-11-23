use super::support::{assert_type, compile, connect, document, ir_id, lower_graph, node};
use crate::graph_authoring::{
    ShaderGraphDescriptorKeys as Keys, shader_graph_node_is_polymorphic, shader_graph_node_kinds,
};
use crate::graph_compiler::NodeKind;
use acacia_core::PortDirection;
use acacia_graph::{GraphElementId, descriptor};

fn graph(screen: acacia_graph::GraphNode) -> acacia_graph::GraphDocument {
    let mut graph = document();
    let pattern = node(Keys::NODE_CHECKERBOARD);
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    connect(&mut graph, &screen, 0, &pattern, 0);
    connect(&mut graph, &pattern, 2, &output, 1);
    graph.nodes = vec![screen, pattern, output];
    graph
}

#[test]
fn screen_position_is_a_fixed_vec2_input_and_lowers_to_clip_space_uv() {
    let definition = shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == Keys::NODE_SCREEN_POSITION)
        .unwrap();
    assert_eq!(definition.category, "Input");
    assert_eq!(definition.ports.len(), 1);
    let port = &definition.ports[0];
    assert_eq!(port.display_name, "UV");
    assert_eq!(port.direction, PortDirection::Output);
    assert_eq!(port.reference.key.as_str(), Keys::PORT_OUTPUT);
    assert_eq!(port.data_type.key.as_str(), Keys::TYPE_VEC2);
    assert!(!shader_graph_node_is_polymorphic(Keys::NODE_SCREEN_POSITION));
    let screen = node(Keys::NODE_SCREEN_POSITION);
    let source = graph(screen.clone());
    let lowered = lower_graph(&source).unwrap();
    let id = ir_id(&lowered, &screen);
    assert_eq!(
        lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind,
        NodeKind::ScreenPosition
    );
    let compiled = compile(&lowered);
    assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
    assert_type(&compiled, &format!("n{id}"), 2);
}

#[test]
fn screen_position_rejects_incorrect_authored_output_types() {
    for ty in [Keys::TYPE_FLOAT, Keys::TYPE_VEC3, Keys::TYPE_TEXTURE_2D] {
        let mut screen = node(Keys::NODE_SCREEN_POSITION);
        let port = screen.ports[0].id;
        screen.ports[0].data_type = descriptor(ty).unwrap();
        let Err(failure) = lower_graph(&graph(screen)) else {
            panic!("screen position accepted {ty}");
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.port_type"
                    && diagnostic.element == Some(GraphElementId::Port(port)))
        );
    }
}
