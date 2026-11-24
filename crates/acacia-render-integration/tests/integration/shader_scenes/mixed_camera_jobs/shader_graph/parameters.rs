use super::*;
use acacia_core::VariableScope;
use acacia_graph::{EdgeId, GraphDocument, GraphEdge, GraphEndpoint, GraphNode, GraphVariable, VariableId, descriptor};
use acacia_shader::shader_graph_node_kinds;
use serde_json::json;

const UNLIT_COLOR: usize = 0;

fn node(kind: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|entry| entry.reference.key.as_str() == kind)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn connect(graph: &mut GraphDocument, from: &GraphNode, port: usize, to: &GraphNode, input: usize) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(from.ports[port].id),
        },
        to: GraphEndpoint {
            node: to.id,
            port: Some(to.ports[input].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

fn variable(name: &str, data_type: &str, default: GraphValue, order: i32) -> GraphVariable {
    GraphVariable {
        id: VariableId::new(),
        name: name.into(),
        data_type: descriptor(data_type).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(default),
        order,
        extensions: Default::default(),
    }
}

fn parameter(variable: &GraphVariable) -> GraphNode {
    let mut parameter = node(Keys::NODE_CONSTANT_FLOAT);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable.id),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_PARAMETER_VALUE).unwrap();
    parameter.ports[0].data_type = variable.data_type.clone();
    parameter
}

/// An unlit graph whose red is a Branch on the Bool `Flip` between one and
/// zero, whose green is the UInt `Mask` and whose blue is the Int `Count`.
/// By default it draws yellow.
fn flag_graph() -> GraphDocument {
    let mut graph = graph_of(Keys::NODE_OUTPUT_UNLIT, &[]);
    let output = graph.nodes[0].clone();
    let variables = [
        variable("Flip", Keys::TYPE_BOOL, GraphValue::Bool(true), 0),
        variable("Count", Keys::TYPE_INT, GraphValue::I64(0), 1),
        variable("Mask", Keys::TYPE_UINT, GraphValue::U64(1), 2),
    ];
    let [flip, count, mask] = variables.each_ref().map(parameter);
    let branch = node(Keys::NODE_BRANCH);
    let combine = node(Keys::NODE_COMBINE);
    connect(&mut graph, &flip, 0, &branch, 0);
    connect(&mut graph, &branch, 3, &combine, 0);
    connect(&mut graph, &mask, 0, &combine, 1);
    connect(&mut graph, &count, 0, &combine, 2);
    connect(&mut graph, &combine, 4, &output, UNLIT_COLOR);
    graph.nodes.extend([flip, count, mask, branch, combine]);
    graph.variables.extend(variables);
    graph
}

#[test]
fn bool_int_and_uint_parameters_drive_each_material_instance_of_a_graph() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    let mut graph = bake_graph(&flag_graph(), AlphaMode::Opaque);
    let mut drawn = Vec::new();
    // Each channel turns on and off across the instances, so a value read
    // from another parameter's offset shows.
    for (properties, color) in [
        (json!({}), [1.0, 1.0, 0.0]),
        (
            json!({ "Flip": { "bool": false }, "Count": { "int": 1 }, "Mask": { "int": 0 } }),
            [0.0, 0.0, 1.0],
        ),
        (
            json!({ "Flip": { "bool": false }, "Count": { "int": 1 }, "Mask": { "int": 1 } }),
            [0.0, 1.0, 1.0],
        ),
    ] {
        let reference = UnlitMaterial::default().with_base_color(Color::new(color[0], color[1], color[2], 1.0));
        let want = world_space_pixels(&gpu, 1, &reference, None, &disabled, NO_EXTRA);
        assert!(
            !drawn.contains(&want[1]),
            "{color:?} draws as another instance: {want:?}"
        );
        drawn.push(want[1]);
        graph.properties = properties.clone();
        assert_eq!(graph_pixels(&gpu, 1, &graph, &disabled, NO_EXTRA), want, "{properties}");
    }
}
