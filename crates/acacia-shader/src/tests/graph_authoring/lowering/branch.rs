use super::support::{compile, composed_module, connect, document, ir_id, lower_graph, node};
use crate::ShaderGraphValue;
use crate::graph_authoring::{
    ShaderGraphDescriptorKeys as Keys, shader_graph_node_is_polymorphic, shader_graph_port_is_polymorphic,
};
use acacia_core::VariableScope;
use acacia_graph::{GraphDocument, GraphElementId, GraphNode, GraphValue, GraphVariable, VariableId, descriptor};

/// A Branch feeding the unlit colour, with nothing on its inputs.
fn branch_graph() -> (GraphDocument, GraphNode) {
    let mut graph = document();
    let branch = node(Keys::NODE_BRANCH);
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    connect(&mut graph, &branch, 3, &output, 0);
    graph.nodes = vec![branch.clone(), output];
    (graph, branch)
}

#[test]
fn only_the_branch_predicate_keeps_its_own_type() {
    let branch = node(Keys::NODE_BRANCH);
    assert!(shader_graph_node_is_polymorphic(Keys::NODE_BRANCH));
    let polymorphic: Vec<_> = branch
        .ports
        .iter()
        .map(|port| shader_graph_port_is_polymorphic(Keys::NODE_BRANCH, port.definition.key.as_str()))
        .collect();
    assert_eq!(polymorphic, [false, true, true, true]);
    assert_eq!(branch.ports[0].data_type.key.as_str(), Keys::TYPE_BOOL);
    assert!(shader_graph_port_is_polymorphic(Keys::NODE_LERP, Keys::PORT_INPUT_0));
    assert!(!shader_graph_port_is_polymorphic(
        Keys::NODE_REFRACT,
        Keys::PORT_INPUT_0
    ));
}

#[test]
fn a_bool_parameter_drives_the_branch_predicate() {
    let (mut graph, branch) = branch_graph();
    let flip = GraphVariable {
        id: VariableId::new(),
        name: "Flip".into(),
        data_type: descriptor(Keys::TYPE_BOOL).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Bool(true)),
        order: 0,
        extensions: Default::default(),
    };
    let mut parameter = node(Keys::NODE_CONSTANT_COLOR);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(flip.id),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_PARAMETER_VALUE).unwrap();
    parameter.ports[0].data_type = flip.data_type.clone();
    connect(&mut graph, &parameter, 0, &branch, 0);
    graph.nodes.push(parameter);
    graph.variables.push(flip);

    let lowered = lower_graph(&graph).unwrap();
    let compiled = compile(&lowered);
    let flip_symbol = format!("n{}", ir_id(&lowered, &graph.nodes[2]));
    let branch_symbol = format!("n{}", ir_id(&lowered, &branch));
    assert!(
        compiled.wgsl.contains(&format!("let {flip_symbol} = material.Flip;")),
        "{}",
        compiled.wgsl
    );
    assert!(
        compiled.wgsl.contains(&format!("let {branch_symbol} = select(n"))
            && compiled.wgsl.contains(&format!(", {flip_symbol} != 0u);")),
        "{}",
        compiled.wgsl
    );
    composed_module(&compiled);
    assert_eq!(compiled.reflection().uniforms[0].default, ShaderGraphValue::Bool(true));
}

#[test]
fn an_unconnected_predicate_selects_on_its_bool_default() {
    let (mut graph, branch) = branch_graph();
    graph.nodes[0].ports[0].default_value = Some(GraphValue::Bool(true));
    let lowered = lower_graph(&graph).unwrap();
    let compiled = compile(&lowered);
    let branch_symbol = format!("n{}", ir_id(&lowered, &branch));
    assert!(compiled.wgsl.contains(" = 1u;"), "{}", compiled.wgsl);
    assert!(
        compiled.wgsl.contains(&format!("let {branch_symbol} = select(")),
        "{}",
        compiled.wgsl
    );
    composed_module(&compiled);
}

#[test]
fn the_branch_predicate_port_refuses_numeric_types() {
    for ty in [Keys::TYPE_FLOAT, Keys::TYPE_INT, Keys::TYPE_COLOR] {
        let (mut graph, branch) = branch_graph();
        graph.nodes[0].ports[0].data_type = descriptor(ty).unwrap();
        graph.nodes[0].ports[0].default_value = None;
        let Err(failure) = lower_graph(&graph) else {
            panic!("a {ty} predicate lowered");
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.port_type"
                    && diagnostic.element == Some(GraphElementId::Port(branch.ports[0].id))),
            "{ty}: {:?}",
            failure.diagnostics
        );
    }
    for ty in [Keys::TYPE_VEC3, Keys::TYPE_COLOR] {
        let (mut graph, _) = branch_graph();
        for port in 1..=2 {
            graph.nodes[0].ports[port].data_type = descriptor(ty).unwrap();
            graph.nodes[0].ports[port].default_value = None;
        }
        graph.nodes[0].ports[3].data_type = descriptor(ty).unwrap();
        let lowered = lower_graph(&graph);
        assert!(lowered.is_ok(), "{ty} branch inputs are numeric");
    }
}
