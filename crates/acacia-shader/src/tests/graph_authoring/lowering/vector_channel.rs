use acacia_core::AssetId;
use acacia_core::PortDirection;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphDocument, GraphEdge,
    GraphElementId, GraphEndpoint, GraphId, GraphNode, GraphTargetProfile, GraphValue, descriptor,
};

use super::{LoweredGraph, NodeKind, lower};
use crate::graph_authoring::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain, shader_graph_node_kinds,
};
use crate::graph_compiler::{CompiledGraph, compile_graph};

fn node(key: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

struct Resolver;

impl GraphAssetResolver for Resolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

fn document() -> GraphDocument {
    GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION)
}

fn connect(graph: &mut GraphDocument, source: &GraphNode, from: usize, target: &GraphNode, to: usize) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: source.id,
            port: Some(source.ports[from].id),
        },
        to: GraphEndpoint {
            node: target.id,
            port: Some(target.ports[to].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

fn lower_graph(graph: &GraphDocument) -> Result<LoweredGraph, acacia_graph::GraphCompileError> {
    let target = GraphTargetProfile::default();
    let mut resolver = Resolver;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    lower(graph, &mut context)
}

fn ir_id(lowered: &LoweredGraph, node: &GraphNode) -> u32 {
    lowered
        .source_node_by_ir
        .iter()
        .find_map(|(ir, source)| (*source == node.id).then_some(*ir))
        .unwrap()
}

fn compile(lowered: &LoweredGraph) -> CompiledGraph {
    compile_graph(&lowered.ir, &Default::default()).expect("vector/channel WGSL validates")
}

fn assert_type(compiled: &CompiledGraph, symbol: &str, width: u32) {
    let declaration = format!("    let {symbol} = ");
    let mut source = String::new();
    for line in compiled.wgsl.lines() {
        source.push_str(line);
        source.push('\n');
        if line.starts_with(&declaration) {
            source.push_str(&format!("    var type_probe = {symbol};\n"));
        }
    }
    let module = naga::front::wgsl::parse_str(&source).unwrap();
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap();
    let entry = module
        .entry_points
        .iter()
        .find(|entry| entry.name == "fs_main")
        .unwrap();
    let (_, probe) = entry
        .function
        .local_variables
        .iter()
        .find(|(_, local)| local.name.as_deref() == Some("type_probe"))
        .expect("typed result probe");
    let scalar = naga::Scalar {
        kind: naga::ScalarKind::Float,
        width: 4,
    };
    let expected = match width {
        1 => naga::TypeInner::Scalar(scalar),
        2 => naga::TypeInner::Vector {
            size: naga::VectorSize::Bi,
            scalar,
        },
        3 => naga::TypeInner::Vector {
            size: naga::VectorSize::Tri,
            scalar,
        },
        4 => naga::TypeInner::Vector {
            size: naga::VectorSize::Quad,
            scalar,
        },
        _ => unreachable!(),
    };
    assert_eq!(module.types[probe.ty].inner, expected, "{symbol}");
}

fn graph_with(candidate: &GraphNode) -> GraphDocument {
    let mut graph = document();
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    let index = candidate
        .ports
        .iter()
        .position(|port| port.direction == PortDirection::Output)
        .unwrap();
    connect(&mut graph, candidate, index, &output, 1);
    graph.nodes = vec![candidate.clone(), output];
    graph
}

struct VectorCase {
    key: &'static str,
    kind: NodeKind,
    names: &'static [&'static str],
    width: u32,
}

fn vector_cases() -> Vec<VectorCase> {
    vec![
        VectorCase {
            key: Keys::NODE_DOT,
            kind: NodeKind::Dot,
            names: &["A", "B"],
            width: 1,
        },
        VectorCase {
            key: Keys::NODE_CROSS,
            kind: NodeKind::Cross,
            names: &["A", "B"],
            width: 3,
        },
        VectorCase {
            key: Keys::NODE_NORMALIZE,
            kind: NodeKind::Normalize,
            names: &["In"],
            width: 3,
        },
        VectorCase {
            key: Keys::NODE_LENGTH,
            kind: NodeKind::Length,
            names: &["In"],
            width: 1,
        },
        VectorCase {
            key: Keys::NODE_DISTANCE,
            kind: NodeKind::Distance,
            names: &["A", "B"],
            width: 1,
        },
        VectorCase {
            key: Keys::NODE_REFLECT,
            kind: NodeKind::Reflect,
            names: &["Incident", "Normal"],
            width: 3,
        },
    ]
}

#[test]
fn vector_lowering_preserves_operations_port_order_and_vec3_result_types() {
    for case in vector_cases() {
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|kind| kind.reference.key.as_str() == case.key)
            .unwrap();
        let names: Vec<_> = definition
            .ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
            .map(|port| port.display_name.as_str())
            .collect();
        assert_eq!(names, case.names);
        let mut candidate = node(case.key);
        let values = [[0.25, 0.5, 0.75], [0.75, 0.5, 0.25]];
        for (index, port) in candidate
            .ports
            .iter_mut()
            .filter(|port| port.direction == PortDirection::Input)
            .enumerate()
        {
            port.default_value = Some(GraphValue::Vec3(values[index]));
        }
        let mut graph = graph_with(&candidate);
        candidate.ports.reverse();
        for port in &mut candidate.ports {
            port.order = -port.order;
        }
        graph.nodes[0] = candidate.clone();
        let lowered = lower_graph(&graph).unwrap();
        let id = ir_id(&lowered, &candidate);
        assert_eq!(
            lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind,
            case.kind
        );
        for (index, value) in values.iter().take(case.names.len()).enumerate() {
            let edge = lowered
                .ir
                .edges
                .iter()
                .find(|edge| edge.target_node == id && edge.target_port == index as u32)
                .unwrap();
            assert_eq!(edge.source_port, 0);
            let constant = lowered
                .ir
                .nodes
                .iter()
                .find(|node| node.id == edge.source_node)
                .unwrap();
            assert_eq!(
                constant.kind,
                NodeKind::ConstVec3(value.map(|component| component as f32))
            );
        }
        assert_type(&compile(&lowered), &format!("n{id}"), case.width);
    }
}

#[test]
fn polymorphic_vector_nodes_preserve_width_or_reduce_to_a_scalar() {
    for case in vector_cases().into_iter().filter(|case| case.key != Keys::NODE_CROSS) {
        for (key, value, width) in [
            (Keys::NODE_CONSTANT_VEC2, GraphValue::Vec2([0.25, 0.75]), 2),
            (Keys::NODE_CONSTANT_VEC3, GraphValue::Vec3([0.25, 0.5, 0.75]), 3),
            (Keys::NODE_CONSTANT_VEC4, GraphValue::Vec4([0.25, 0.5, 0.75, 1.0]), 4),
            (Keys::NODE_CONSTANT_COLOR, GraphValue::Color([0.25, 0.5, 0.75, 1.0]), 4),
        ] {
            let candidate = node(case.key);
            let mut graph = graph_with(&candidate);
            for input in 0..case.names.len() {
                let mut source = node(key);
                source
                    .properties
                    .insert(descriptor(Keys::PROPERTY_VALUE).unwrap().key, value.clone());
                connect(&mut graph, &source, 0, &candidate, input);
                graph.nodes.push(source);
            }
            let lowered = lower_graph(&graph).unwrap();
            let expected = if case.width == 1 { 1 } else { width };
            assert_type(
                &compile(&lowered),
                &format!("n{}", ir_id(&lowered, &candidate)),
                expected,
            );
        }
    }
}

#[test]
fn cross_requires_vec3_authored_ports() {
    for ty in [Keys::TYPE_FLOAT, Keys::TYPE_VEC2, Keys::TYPE_VEC4, Keys::TYPE_COLOR] {
        for index in 0..3 {
            let mut candidate = node(Keys::NODE_CROSS);
            let port = candidate.ports[index].id;
            candidate.ports[index].data_type = descriptor(ty).unwrap();
            let failure = match lower_graph(&graph_with(&candidate)) {
                Ok(_) => panic!("Cross accepted {ty} at port {index}"),
                Err(failure) => failure,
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
}

#[test]
fn split_channels_feed_combine_in_rgba_order() {
    let mut split = node(Keys::NODE_SPLIT);
    split.ports[0].default_value = Some(GraphValue::Vec4([0.25, 0.5, 0.75, 1.0]));
    let mut combine = node(Keys::NODE_COMBINE);
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    let mut graph = document();
    for index in 0..4 {
        assert_eq!(split.ports[index + 1].data_type.key.as_str(), Keys::TYPE_FLOAT);
        connect(&mut graph, &split, index + 1, &combine, index);
    }
    connect(&mut graph, &combine, 4, &output, 0);
    split.ports.reverse();
    combine.ports.reverse();
    graph.nodes = vec![split.clone(), combine.clone(), output];
    let lowered = lower_graph(&graph).unwrap();
    let split_id = ir_id(&lowered, &split);
    let combine_id = ir_id(&lowered, &combine);
    assert_eq!(
        lowered.ir.nodes.iter().find(|node| node.id == split_id).unwrap().kind,
        NodeKind::Split
    );
    assert_eq!(
        lowered.ir.nodes.iter().find(|node| node.id == combine_id).unwrap().kind,
        NodeKind::Combine
    );
    for index in 0..4 {
        assert!(lowered.ir.edges.iter().any(|edge| edge.source_node == split_id
            && edge.source_port == index
            && edge.target_node == combine_id
            && edge.target_port == index));
    }
    let compiled = compile(&lowered);
    for channel in ["x", "y", "z", "w"] {
        assert_type(&compiled, &format!("n{split_id}_{channel}"), 1);
    }
    assert_type(&compiled, &format!("n{combine_id}"), 4);
}

#[test]
fn swizzle_masks_select_the_expected_operation_and_result_width() {
    for mask in ["x", "ra", "zyx", "rgba", "xxxx", "rrgg"] {
        let mut candidate = node(Keys::NODE_SWIZZLE);
        candidate.properties.insert(
            descriptor(Keys::PROPERTY_MASK).unwrap().key,
            GraphValue::String(mask.to_string()),
        );
        let lowered = lower_graph(&graph_with(&candidate)).unwrap();
        let id = ir_id(&lowered, &candidate);
        assert_eq!(
            lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind,
            NodeKind::Swizzle(mask.to_string())
        );
        assert_type(&compile(&lowered), &format!("n{id}"), mask.len() as u32);
    }
}

#[test]
fn invalid_swizzle_masks_report_the_node_property() {
    let mut values: Vec<_> = ["", "xyzwx", "xr", "gxy", "X", "0", " x", "é"]
        .into_iter()
        .map(|mask| GraphValue::String(mask.to_string()))
        .collect();
    values.push(GraphValue::F64(1.0));
    for value in values {
        let mut candidate = node(Keys::NODE_SWIZZLE);
        candidate
            .properties
            .insert(descriptor(Keys::PROPERTY_MASK).unwrap().key, value);
        let failure = match lower_graph(&graph_with(&candidate)) {
            Ok(_) => panic!("invalid mask was accepted"),
            Err(failure) => failure,
        };
        assert!(failure.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "shader.node_property"
                && diagnostic.element == Some(GraphElementId::Node(candidate.id))
                && diagnostic
                    .property
                    .as_ref()
                    .is_some_and(|property| property.key.as_str() == Keys::PROPERTY_MASK)
        }));
    }
}

#[test]
fn all_vector_and_channel_nodes_compile_with_palette_defaults() {
    for key in [
        Keys::NODE_DOT,
        Keys::NODE_CROSS,
        Keys::NODE_NORMALIZE,
        Keys::NODE_LENGTH,
        Keys::NODE_DISTANCE,
        Keys::NODE_REFLECT,
        Keys::NODE_SPLIT,
        Keys::NODE_COMBINE,
        Keys::NODE_SWIZZLE,
    ] {
        let candidate = node(key);
        let lowered = lower_graph(&graph_with(&candidate)).unwrap();
        compile(&lowered);
    }
    let combine = node(Keys::NODE_COMBINE);
    let lowered = lower_graph(&graph_with(&combine)).unwrap();
    let id = ir_id(&lowered, &combine);
    for (index, value) in [0.0, 0.0, 0.0, 1.0].into_iter().enumerate() {
        let edge = lowered
            .ir
            .edges
            .iter()
            .find(|edge| edge.target_node == id && edge.target_port == index as u32)
            .unwrap();
        assert_eq!(
            lowered
                .ir
                .nodes
                .iter()
                .find(|node| node.id == edge.source_node)
                .unwrap()
                .kind,
            NodeKind::ConstFloat(value)
        );
    }
}
