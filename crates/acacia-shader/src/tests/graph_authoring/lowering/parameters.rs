use super::support::{compile, composed_module, connect, document, ir_id, lower_graph, node};
use crate::ShaderGraphValue;
use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use acacia_core::VariableScope;
use acacia_graph::{GraphDocument, GraphElementId, GraphNode, GraphValue, GraphVariable, VariableId, descriptor};

fn variable(name: &str, data_type: &str, default_value: Option<GraphValue>) -> GraphVariable {
    GraphVariable {
        id: VariableId::new(),
        name: name.into(),
        data_type: descriptor(data_type).unwrap(),
        scope: VariableScope::Input,
        default_value,
        order: 0,
        extensions: Default::default(),
    }
}

fn parameter(variable: &GraphVariable) -> GraphNode {
    let mut parameter = node(Keys::NODE_CONSTANT_COLOR);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable.id),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    parameter.ports[0].data_type = variable.data_type.clone();
    parameter
}

/// An unlit graph declaring `variables` in order, whose alpha reads the one
/// at `alpha`.
fn graph(variables: Vec<GraphVariable>, alpha: usize) -> GraphDocument {
    let mut graph = document();
    let parameter = parameter(&variables[alpha]);
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    connect(&mut graph, &parameter, 0, &output, 1);
    graph.nodes = vec![parameter, output];
    for (order, mut variable) in (0..).zip(variables) {
        variable.order = order;
        graph.variables.push(variable);
    }
    graph
}

fn integer_variables() -> Vec<GraphVariable> {
    vec![
        variable("Count", Keys::TYPE_INT, Some(GraphValue::I64(-3))),
        variable("Mask", Keys::TYPE_UINT, Some(GraphValue::U64(7))),
        variable("Flip", Keys::TYPE_BOOL, Some(GraphValue::Bool(true))),
        variable("Unset", Keys::TYPE_INT, None),
    ]
}

#[test]
fn int_uint_and_bool_parameters_become_typed_uniform_members() {
    for (alpha, name) in [(0, "Count"), (1, "Mask"), (2, "Flip"), (3, "Unset")] {
        let graph = graph(integer_variables(), alpha);
        let lowered = lower_graph(&graph).unwrap();
        let compiled = compile(&lowered);
        let composed = compiled.compose(&Default::default()).unwrap();
        for member in ["Count: i32", "Mask: u32", "Flip: u32", "Unset: i32"] {
            assert!(composed.contains(&format!("\n    {member},\n")), "{name}: {member}");
        }
        let symbol = format!("n{}", ir_id(&lowered, &graph.nodes[0]));
        assert!(
            compiled.wgsl.contains(&format!("let {symbol} = material.{name};")),
            "{name}"
        );
        assert!(
            compiled.wgsl.contains(&format!("f32({symbol})")),
            "{name} reads as the Float alpha"
        );
        composed_module(&compiled);
        let defaults: Vec<_> = compiled
            .reflection()
            .uniforms
            .iter()
            .map(|uniform| (uniform.name.clone(), uniform.default))
            .collect();
        assert_eq!(
            defaults,
            [
                ("Count".to_owned(), ShaderGraphValue::Int(-3)),
                ("Mask".to_owned(), ShaderGraphValue::UInt(7)),
                ("Flip".to_owned(), ShaderGraphValue::Bool(true)),
                ("Unset".to_owned(), ShaderGraphValue::Int(0)),
            ],
            "{name}"
        );
    }
}

#[test]
fn integer_defaults_outside_their_word_are_reported_on_the_variable() {
    for (data_type, value) in [
        (Keys::TYPE_INT, GraphValue::I64(i64::from(i32::MAX) + 1)),
        (Keys::TYPE_INT, GraphValue::I64(i64::from(i32::MIN) - 1)),
        (Keys::TYPE_UINT, GraphValue::U64(u64::from(u32::MAX) + 1)),
    ] {
        let graph = graph(vec![variable("Count", data_type, Some(value.clone()))], 0);
        let Err(failure) = lower_graph(&graph) else {
            panic!("{value:?} fits {data_type}");
        };
        let diagnostic = failure
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "shader.parameter_default_value")
            .expect("range diagnostic");
        assert_eq!(
            diagnostic.element,
            Some(GraphElementId::Variable(graph.variables[0].id))
        );
        assert!(diagnostic.message.contains("does not fit in"), "{value:?}");
    }
}

#[test]
fn integer_and_bool_defaults_need_their_own_value_tag() {
    for (data_type, value) in [
        (Keys::TYPE_INT, GraphValue::U64(3)),
        (Keys::TYPE_UINT, GraphValue::I64(3)),
        (Keys::TYPE_BOOL, GraphValue::U64(1)),
    ] {
        let graph = graph(vec![variable("Flag", data_type, Some(value.clone()))], 0);
        let Err(failure) = lower_graph(&graph) else {
            panic!("{value:?} accepted as {data_type}");
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.parameter_default_type"
                    && diagnostic.element == Some(GraphElementId::Variable(graph.variables[0].id))),
            "{value:?}"
        );
    }
}
