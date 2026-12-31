use acacia_core::PortDirection;
use acacia_graph::{GraphElementId, descriptor};

use super::NodeKind;
use super::support::{assert_type, compile, connect, document, graph_with, ir_id, lower_graph, node};
use crate::graph_authoring::{ShaderGraphDescriptorKeys as Keys, shader_graph_node_kinds};

struct Case {
    key: &'static str,
    kind: NodeKind,
    name: &'static str,
    ty: &'static str,
    width: u32,
    expression: &'static str,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            key: Keys::NODE_CAMERA_POSITION,
            kind: NodeKind::CameraPosition,
            name: "Position",
            ty: Keys::TYPE_VEC3,
            width: 3,
            expression: "camera.camera_position",
        },
        Case {
            key: Keys::NODE_WORLD_POSITION,
            kind: NodeKind::WorldPosition,
            name: "Position",
            ty: Keys::TYPE_VEC3,
            width: 3,
            expression: "in.world_position",
        },
        Case {
            key: Keys::NODE_VIEW_DIRECTION,
            kind: NodeKind::ViewDirection,
            name: "Direction",
            ty: Keys::TYPE_VEC3,
            width: 3,
            expression: "normalize(camera.camera_position - in.world_position)",
        },
        Case {
            key: Keys::NODE_NORMAL_DIRECTION,
            kind: NodeKind::NormalDirection,
            name: "Normal",
            ty: Keys::TYPE_VEC3,
            width: 3,
            expression: "normalize(in.world_normal)",
        },
        Case {
            key: Keys::NODE_VERTEX_COLOR,
            kind: NodeKind::VertexColor,
            name: "Color",
            ty: Keys::TYPE_COLOR,
            width: 4,
            expression: "in.color",
        },
    ]
}

#[test]
fn geometry_inputs_lower_to_typed_ir_and_the_expected_wgsl_source() {
    for case in cases() {
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|kind| kind.reference.key.as_str() == case.key)
            .unwrap();
        assert_eq!(definition.category, "Input");
        assert_eq!(definition.ports.len(), 1);
        let port = &definition.ports[0];
        assert_eq!(port.direction, PortDirection::Output);
        assert_eq!(port.reference.key.as_str(), Keys::PORT_OUTPUT);
        assert_eq!(port.display_name, case.name);
        assert_eq!(port.data_type.key.as_str(), case.ty);
        let candidate = node(case.key);
        let lowered = lower_graph(&graph_with(&candidate)).unwrap();
        let id = ir_id(&lowered, &candidate);
        assert_eq!(
            lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind,
            case.kind
        );
        assert!(!lowered.ir.edges.iter().any(|edge| edge.target_node == id));
        assert!(
            lowered
                .ir
                .edges
                .iter()
                .any(|edge| edge.source_node == id && edge.source_port == 0)
        );
        let compiled = compile(&lowered);
        assert!(
            compiled.wgsl.contains(&format!("let n{id} = {};", case.expression)),
            "{}",
            case.key
        );
        assert_type(&compiled, &format!("n{id}"), case.width);
    }
}

#[test]
fn geometry_inputs_compile_to_pbr_with_their_declared_value_types() {
    for case in cases() {
        let candidate = node(case.key);
        let pbr = node(Keys::NODE_OUTPUT_PBR);
        let mut graph = document();
        let input = if case.ty == Keys::TYPE_COLOR { 0 } else { 1 };
        connect(&mut graph, &candidate, 0, &pbr, input);
        graph.nodes = vec![candidate.clone(), pbr];
        let lowered = lower_graph(&graph).unwrap();
        let compiled = compile(&lowered);
        assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
        assert_type(&compiled, &format!("n{}", ir_id(&lowered, &candidate)), case.width);
    }
}

#[test]
fn geometry_outputs_reject_incorrect_authored_port_types() {
    for case in cases() {
        for ty in [Keys::TYPE_FLOAT, Keys::TYPE_TEXTURE_2D] {
            let mut candidate = node(case.key);
            let port_id = candidate.ports[0].id;
            candidate.ports[0].data_type = descriptor(ty).unwrap();
            let failure = match lower_graph(&graph_with(&candidate)) {
                Ok(_) => panic!("geometry output '{}' accepted {ty}", case.key),
                Err(failure) => failure,
            };
            assert!(
                failure
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code == "shader.port_type"
                        && diagnostic.element == Some(GraphElementId::Port(port_id)))
            );
        }
    }
}
