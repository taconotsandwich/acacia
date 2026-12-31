use acacia_core::PortDirection;
use acacia_graph::{GraphValue, descriptor};

use super::NodeKind;
use super::support::{compile, graph_with, ir_id, lower_graph, node};
use crate::graph_authoring::{ShaderGraphDescriptorKeys as Keys, shader_graph_node_kinds};

struct Case {
    key: &'static str,
    names: &'static [&'static str],
    defaults: Vec<Option<GraphValue>>,
    output: &'static str,
}

fn f(value: f64) -> Option<GraphValue> {
    Some(GraphValue::F64(value))
}
fn v2(value: [f64; 2]) -> Option<GraphValue> {
    Some(GraphValue::Vec2(value))
}
fn v3(value: [f64; 3]) -> Option<GraphValue> {
    Some(GraphValue::Vec3(value))
}
fn uv0() -> Option<GraphValue> {
    Some(GraphValue::Enum(descriptor(Keys::DEFAULT_UV0).unwrap().key))
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            key: Keys::NODE_REMAP,
            names: &["In", "In Min", "In Max", "Out Min", "Out Max"],
            defaults: vec![f(0.0), f(0.0), f(1.0), f(0.0), f(1.0)],
            output: "Result",
        },
        Case {
            key: Keys::NODE_REFRACT,
            names: &["Incident", "Normal", "Eta"],
            defaults: vec![v3([0.0, 0.0, -1.0]), v3([0.0, 0.0, 1.0]), f(1.0)],
            output: "Direction",
        },
        Case {
            key: Keys::NODE_NOISE_SIMPLEX,
            names: &["UV", "Scale"],
            defaults: vec![uv0(), f(1.0)],
            output: "Value",
        },
        Case {
            key: Keys::NODE_NOISE_VALUE,
            names: &["UV", "Scale"],
            defaults: vec![uv0(), f(1.0)],
            output: "Value",
        },
        Case {
            key: Keys::NODE_NOISE_VORONOI,
            names: &["UV", "Scale"],
            defaults: vec![uv0(), f(1.0)],
            output: "Value",
        },
        Case {
            key: Keys::NODE_SHAPE_CIRCLE,
            names: &["UV", "Center", "Radius"],
            defaults: vec![uv0(), v2([0.5, 0.5]), f(0.5)],
            output: "Distance",
        },
        Case {
            key: Keys::NODE_SHAPE_RECT,
            names: &["UV", "Center", "Half Size"],
            defaults: vec![uv0(), v2([0.5, 0.5]), v2([0.5, 0.5])],
            output: "Distance",
        },
        Case {
            key: Keys::NODE_SHAPE_ROUNDED_RECT,
            names: &["UV", "Center", "Half Size", "Corner Radius"],
            defaults: vec![uv0(), v2([0.5, 0.5]), v2([0.5, 0.5]), f(0.0)],
            output: "Distance",
        },
        Case {
            key: Keys::NODE_SHAPE_POLYGON,
            names: &["UV", "Center", "Radius", "Sides"],
            defaults: vec![uv0(), v2([0.5, 0.5]), f(0.5), f(3.0)],
            output: "Distance",
        },
        Case {
            key: Keys::NODE_POLAR,
            names: &["UV"],
            defaults: vec![uv0()],
            output: "UV",
        },
        Case {
            key: Keys::NODE_SPHERIZE,
            names: &["UV", "Strength"],
            defaults: vec![uv0(), f(0.0)],
            output: "UV",
        },
        Case {
            key: Keys::NODE_FLIPBOOK,
            names: &["UV", "Frame", "Columns", "Rows"],
            defaults: vec![uv0(), f(0.0), f(1.0), f(1.0)],
            output: "UV",
        },
        Case {
            key: Keys::NODE_SAMPLE_RAMP,
            names: &["Texture", "T"],
            defaults: vec![None, f(0.0)],
            output: "Color",
        },
        Case {
            key: Keys::NODE_TEXTURE_SIZE,
            names: &["Texture"],
            defaults: vec![None],
            output: "Size",
        },
        Case {
            key: Keys::NODE_COLOR_SPACE_CONVERSION,
            names: &["Color"],
            defaults: vec![v3([0.0; 3])],
            output: "Color",
        },
    ]
}

fn default_kind(value: &GraphValue) -> NodeKind {
    match value {
        GraphValue::F64(value) => NodeKind::ConstFloat(*value as f32),
        GraphValue::Vec2(value) => NodeKind::ConstVec2(value.map(|component| component as f32)),
        GraphValue::Vec3(value) => NodeKind::ConstVec3(value.map(|component| component as f32)),
        GraphValue::Enum(key) if key.as_str() == Keys::DEFAULT_UV0 => NodeKind::VertexUV,
        _ => panic!("unexpected default"),
    }
}

#[test]
fn older_nodes_declare_role_names_and_lower_meaningful_defaults() {
    for case in cases() {
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|kind| kind.reference.key.as_str() == case.key)
            .unwrap();
        let inputs: Vec<_> = definition
            .ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
            .collect();
        assert_eq!(
            inputs.iter().map(|port| port.display_name.as_str()).collect::<Vec<_>>(),
            case.names
        );
        assert_eq!(
            inputs.iter().map(|port| port.default_value.clone()).collect::<Vec<_>>(),
            case.defaults
        );
        let output = definition
            .ports
            .iter()
            .find(|port| port.direction == PortDirection::Output)
            .unwrap();
        assert_eq!(output.display_name, case.output);
        if case.defaults.iter().any(Option::is_none) {
            assert_eq!(inputs[0].data_type.key.as_str(), Keys::TYPE_TEXTURE_2D);
            continue;
        }
        let candidate = node(case.key);
        let lowered = lower_graph(&graph_with(&candidate)).unwrap();
        let id = ir_id(&lowered, &candidate);
        for (index, value) in case.defaults.iter().enumerate() {
            let edge = lowered
                .ir
                .edges
                .iter()
                .find(|edge| edge.target_node == id && edge.target_port == index as u32)
                .unwrap();
            let source = lowered
                .ir
                .nodes
                .iter()
                .find(|node| node.id == edge.source_node)
                .unwrap();
            assert_eq!(
                source.kind,
                default_kind(value.as_ref().unwrap()),
                "{} input {index}",
                case.key
            );
        }
        compile(&lowered);
    }
}

#[test]
fn arithmetic_defaults_are_additive_zero_and_multiplicative_one() {
    for (key, value) in [
        (Keys::NODE_ADD, 0.0),
        (Keys::NODE_SUBTRACT, 0.0),
        (Keys::NODE_MULTIPLY, 1.0),
        (Keys::NODE_DIVIDE, 1.0),
    ] {
        let candidate = node(key);
        let lowered = lower_graph(&graph_with(&candidate)).unwrap();
        let id = ir_id(&lowered, &candidate);
        for index in 0..2 {
            let edge = lowered
                .ir
                .edges
                .iter()
                .find(|edge| edge.target_node == id && edge.target_port == index)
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
        compile(&lowered);
    }
}

#[test]
fn color_space_conversion_lowers_every_enum_mode_and_rejects_non_enum_values() {
    let mode_key = descriptor(Keys::PROPERTY_MODE).unwrap().key;
    for (enum_key, helper) in [
        (Keys::COLOR_SPACE_SRGB_TO_LINEAR, "sg_srgb_to_linear"),
        (Keys::COLOR_SPACE_LINEAR_TO_SRGB, "sg_linear_to_srgb"),
        (Keys::COLOR_SPACE_RGB_TO_HSV, "sg_rgb_to_hsv"),
        (Keys::COLOR_SPACE_HSV_TO_RGB, "sg_hsv_to_rgb"),
    ] {
        let mut candidate = node(Keys::NODE_COLOR_SPACE_CONVERSION);
        candidate
            .properties
            .insert(mode_key.clone(), GraphValue::Enum(descriptor(enum_key).unwrap().key));
        let compiled = compile(&lower_graph(&graph_with(&candidate)).unwrap());
        assert!(compiled.wgsl.contains(helper), "{enum_key}: {}", compiled.wgsl);
    }

    for invalid in [
        GraphValue::String("srgb_to_linear".to_string()),
        GraphValue::Enum(descriptor("acacia.shader.color_space_mode.unknown").unwrap().key),
    ] {
        let mut candidate = node(Keys::NODE_COLOR_SPACE_CONVERSION);
        candidate.properties.insert(mode_key.clone(), invalid);
        let Err(failure) = lower_graph(&graph_with(&candidate)) else {
            panic!("invalid color space mode accepted");
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.node_property")
        );
    }
}
