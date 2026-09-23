use acacia_core::AssetId;
use acacia_graph::{GraphValue, PortCapacity};

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use crate::graph::descriptor::{AnimationNodeDescriptor, AnimationParameterDefault};

use super::builders::*;
use super::nodes_basic::{asset, play_clip};

#[test]
fn every_node_kind_compiles_and_decodes_together() {
    let (builder, _) = every_kind_graph();
    let decoded = compile_decode(&builder.graph);
    assert_eq!(decoded.nodes.len(), 17);
    assert!(matches!(
        &decoded.nodes[0],
        AnimationNodeDescriptor::Clip { .. }
    ));
    assert!(matches!(
        &decoded.nodes[1],
        AnimationNodeDescriptor::Blend { .. }
    ));
    assert!(matches!(
        &decoded.nodes[2],
        AnimationNodeDescriptor::BlendSpace1D { .. }
    ));
    assert!(matches!(
        &decoded.nodes[3],
        AnimationNodeDescriptor::BlendSpace2D { .. }
    ));
    assert!(matches!(
        &decoded.nodes[4],
        AnimationNodeDescriptor::AdditiveBlend { .. }
    ));
    assert!(matches!(
        &decoded.nodes[5],
        AnimationNodeDescriptor::LayerBlend { .. }
    ));
    assert!(matches!(
        &decoded.nodes[6],
        AnimationNodeDescriptor::StateMachine { .. }
    ));
    assert!(matches!(
        &decoded.nodes[7],
        AnimationNodeDescriptor::Select { .. }
    ));
    assert!(matches!(
        &decoded.nodes[8],
        AnimationNodeDescriptor::Mirror { .. }
    ));
    assert!(matches!(
        &decoded.nodes[9],
        AnimationNodeDescriptor::Inertialize { .. }
    ));
    assert!(matches!(
        &decoded.nodes[10],
        AnimationNodeDescriptor::IKTwoBone { .. }
    ));
    assert!(matches!(
        &decoded.nodes[11],
        AnimationNodeDescriptor::IKChain { .. }
    ));
    assert!(matches!(
        &decoded.nodes[12],
        AnimationNodeDescriptor::LookAt { .. }
    ));
    assert!(matches!(
        &decoded.nodes[13],
        AnimationNodeDescriptor::FootPlacement { .. }
    ));
    assert!(matches!(
        &decoded.nodes[14],
        AnimationNodeDescriptor::FullBodyIK { .. }
    ));
    assert!(matches!(
        &decoded.nodes[15],
        AnimationNodeDescriptor::MotionMatch { .. }
    ));
    assert!(matches!(
        &decoded.nodes[16],
        AnimationNodeDescriptor::MontageSlot { .. }
    ));
    assert!(matches!(
        &decoded.parameters[3].default_value,
        AnimationParameterDefault::Bool(false)
    ));
    assert!(matches!(
        &decoded.parameters[4].default_value,
        AnimationParameterDefault::Trigger
    ));
}

#[test]
fn emitted_type_name_is_animation_graph_asset_type() {
    let (builder, _) = every_kind_graph();
    assert_eq!(
        compile(&builder.graph).expect("compile graph").type_name,
        "acacia.animation3d.animationgraph"
    );
}

#[test]
fn dependencies_include_skeleton_and_every_referenced_clip() {
    let (builder, assets) = every_kind_graph();
    let output = compile(&builder.graph).expect("compile graph");
    for asset in assets {
        assert!(
            output.dependencies.contains(&asset),
            "missing dependency {asset}"
        );
    }
}

fn every_kind_graph() -> (GraphBuilder, Vec<AssetId>) {
    let skeleton = asset("all-skeleton");
    let clip = asset("all-clip");
    let blend_1d_clip = asset("all-blend-1d");
    let blend_2d_clip = asset("all-blend-2d");
    let mirror_map = asset("all-mirror-map");
    let database = asset("all-motion-database");
    let mut builder = GraphBuilder::new(skeleton);
    let float = builder.variable("float", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.5)));
    let int = builder.variable("int", Keys::TYPE_INT, Some(GraphValue::I64(0)));
    let vec3 = builder.variable(
        "vec3",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 1.0, 0.0])),
    );
    builder.variable("bool", Keys::TYPE_BOOL, Some(GraphValue::Bool(false)));
    let trigger = builder.variable("trigger", Keys::TYPE_TRIGGER, None);

    let play = play_clip(&mut builder, clip, Some(float));
    let blend = builder.node(
        Keys::NODE_BLEND,
        Some(Keys::PORT_BLEND_POSE),
        &[
            (Keys::PORT_BLEND_A, PortCapacity::Single),
            (Keys::PORT_BLEND_B, PortCapacity::Single),
        ],
        props([(Keys::PROPERTY_ALPHA_PARAM, variable_value(float))]),
    );
    builder.connect(&play, &blend, Keys::PORT_BLEND_A, None);
    builder.connect(&play, &blend, Keys::PORT_BLEND_B, None);

    let blend_1d = builder.node(
        Keys::NODE_BLEND_SPACE_1D,
        Some(Keys::PORT_BLEND_SPACE_1D_POSE),
        &[],
        props([
            (Keys::PROPERTY_PARAM, variable_value(float)),
            (
                Keys::PROPERTY_ENTRIES,
                list(vec![map([
                    ("position", GraphValue::F64(0.0)),
                    ("clip", asset_value(blend_1d_clip)),
                ])]),
            ),
        ]),
    );
    let blend_2d = builder.node(
        Keys::NODE_BLEND_SPACE_2D,
        Some(Keys::PORT_BLEND_SPACE_2D_POSE),
        &[],
        props([
            (Keys::PROPERTY_PARAM_X, variable_value(float)),
            (Keys::PROPERTY_PARAM_Y, variable_value(float)),
            (
                Keys::PROPERTY_ENTRIES,
                list(vec![map([
                    ("position", GraphValue::Vec2([0.0, 1.0])),
                    ("clip", asset_value(blend_2d_clip)),
                ])]),
            ),
        ]),
    );
    let additive = builder.node(
        Keys::NODE_ADDITIVE_BLEND,
        Some(Keys::PORT_ADDITIVE_BLEND_POSE),
        &[
            (Keys::PORT_ADDITIVE_BLEND_BASE, PortCapacity::Single),
            (Keys::PORT_ADDITIVE_BLEND_ADDITIVE, PortCapacity::Single),
        ],
        props([(Keys::PROPERTY_ALPHA_PARAM, variable_value(float))]),
    );
    builder.connect(&blend, &additive, Keys::PORT_ADDITIVE_BLEND_BASE, None);
    builder.connect(
        &blend_1d,
        &additive,
        Keys::PORT_ADDITIVE_BLEND_ADDITIVE,
        None,
    );
    let layer = builder.node(
        Keys::NODE_LAYER_BLEND,
        Some(Keys::PORT_LAYER_BLEND_POSE),
        &[
            (Keys::PORT_LAYER_BLEND_BASE, PortCapacity::Single),
            (Keys::PORT_LAYER_BLEND_OVERLAY, PortCapacity::Single),
        ],
        props([(Keys::PROPERTY_ALPHA_PARAM, variable_value(float))]),
    );
    builder.connect(&additive, &layer, Keys::PORT_LAYER_BLEND_BASE, None);
    builder.connect(&blend_2d, &layer, Keys::PORT_LAYER_BLEND_OVERLAY, None);
    let machine = builder.node(
        Keys::NODE_STATE_MACHINE,
        Some(Keys::PORT_STATE_MACHINE_POSE),
        &[(Keys::PORT_STATE_MACHINE_STATES_POSE, PortCapacity::Multi)],
        props([
            (
                Keys::PROPERTY_STATES,
                list(vec![map([
                    ("name", GraphValue::String("Idle".to_string())),
                    ("tags", list(Vec::new())),
                ])]),
            ),
            (
                Keys::PROPERTY_TRANSITIONS,
                list(vec![map([
                    ("source", GraphValue::String("any".to_string())),
                    ("target", GraphValue::String("Idle".to_string())),
                    (
                        "condition",
                        map([
                            ("kind", GraphValue::String("trigger".to_string())),
                            ("parameter", variable_value(trigger)),
                        ]),
                    ),
                    ("duration", GraphValue::F64(0.1)),
                    ("priority", GraphValue::I64(0)),
                    ("interruptible", GraphValue::Bool(true)),
                ])]),
            ),
        ]),
    );
    builder.connect(
        &play,
        &machine,
        Keys::PORT_STATE_MACHINE_STATES_POSE,
        Some(0),
    );
    let select = builder.node(
        Keys::NODE_SELECT,
        Some(Keys::PORT_SELECT_POSE),
        &[(Keys::PORT_SELECT_BRANCHES, PortCapacity::Multi)],
        props([(Keys::PROPERTY_CONDITION_PARAM, variable_value(int))]),
    );
    builder.connect(&layer, &select, Keys::PORT_SELECT_BRANCHES, Some(0));
    builder.connect(&machine, &select, Keys::PORT_SELECT_BRANCHES, Some(1));
    let mirror = single_input_node(
        &mut builder,
        Keys::NODE_MIRROR,
        Keys::PORT_MIRROR_POSE,
        Keys::PORT_MIRROR_INPUT,
        props([(Keys::PROPERTY_MIRROR_MAP, asset_value(mirror_map))]),
        &select,
    );
    let inertialize = single_input_node(
        &mut builder,
        Keys::NODE_INERTIALIZE,
        Keys::PORT_INERTIALIZE_POSE,
        Keys::PORT_INERTIALIZE_INPUT,
        props([]),
        &mirror,
    );
    let two_bone = single_input_node(
        &mut builder,
        Keys::NODE_IK_TWO_BONE,
        Keys::PORT_IK_TWO_BONE_POSE,
        Keys::PORT_IK_TWO_BONE_INPUT,
        props([
            (Keys::PROPERTY_ROOT_BONE, GraphValue::U64(1)),
            (Keys::PROPERTY_MID_BONE, GraphValue::U64(2)),
            (Keys::PROPERTY_TIP_BONE, GraphValue::U64(3)),
            (Keys::PROPERTY_TARGET_PARAM, variable_value(vec3)),
            (Keys::PROPERTY_POLE_PARAM, variable_value(vec3)),
            (Keys::PROPERTY_BLEND_WEIGHT, variable_value(float)),
        ]),
        &inertialize,
    );
    let chain = single_input_node(
        &mut builder,
        Keys::NODE_IK_CHAIN,
        Keys::PORT_IK_CHAIN_POSE,
        Keys::PORT_IK_CHAIN_INPUT,
        props([
            (Keys::PROPERTY_TARGET_PARAM, variable_value(vec3)),
            (Keys::PROPERTY_BLEND_WEIGHT, variable_value(float)),
        ]),
        &two_bone,
    );
    let look = single_input_node(
        &mut builder,
        Keys::NODE_LOOK_AT,
        Keys::PORT_LOOK_AT_POSE,
        Keys::PORT_LOOK_AT_INPUT,
        props([(Keys::PROPERTY_TARGET_PARAM, variable_value(vec3))]),
        &chain,
    );
    let foot = single_input_node(
        &mut builder,
        Keys::NODE_FOOT_PLACEMENT,
        Keys::PORT_FOOT_PLACEMENT_POSE,
        Keys::PORT_FOOT_PLACEMENT_INPUT,
        props([
            (Keys::PROPERTY_LEFT_FOOT_BONE, GraphValue::U64(4)),
            (Keys::PROPERTY_RIGHT_FOOT_BONE, GraphValue::U64(7)),
            (
                Keys::PROPERTY_LEFT_IK_CHAIN,
                list(vec![
                    GraphValue::U64(2),
                    GraphValue::U64(3),
                    GraphValue::U64(4),
                ]),
            ),
            (
                Keys::PROPERTY_RIGHT_IK_CHAIN,
                list(vec![
                    GraphValue::U64(5),
                    GraphValue::U64(6),
                    GraphValue::U64(7),
                ]),
            ),
            (Keys::PROPERTY_HIP_BONE, GraphValue::U64(1)),
        ]),
        &look,
    );
    let full_body = single_input_node(
        &mut builder,
        Keys::NODE_FULL_BODY_IK,
        Keys::PORT_FULL_BODY_IK_POSE,
        Keys::PORT_FULL_BODY_IK_INPUT,
        props([]),
        &foot,
    );
    builder.node(
        Keys::NODE_MOTION_MATCH,
        Some(Keys::PORT_MOTION_MATCH_POSE),
        &[],
        props([(Keys::PROPERTY_DATABASE, asset_value(database))]),
    );
    let montage = builder.node(
        Keys::NODE_MONTAGE_SLOT,
        Some(Keys::PORT_MONTAGE_SLOT_POSE),
        &[(Keys::PORT_MONTAGE_SLOT_SOURCE, PortCapacity::Single)],
        props([(
            Keys::PROPERTY_SLOT_NAME,
            GraphValue::String("Default".to_string()),
        )]),
    );
    builder.connect(&full_body, &montage, Keys::PORT_MONTAGE_SLOT_SOURCE, None);
    builder.output(&montage);
    (
        builder,
        vec![
            skeleton,
            clip,
            blend_1d_clip,
            blend_2d_clip,
            mirror_map,
            database,
        ],
    )
}

fn single_input_node(
    builder: &mut GraphBuilder,
    kind: &str,
    output: &str,
    input: &str,
    properties: acacia_graph::PropertyMap,
    source: &NodeHandle,
) -> NodeHandle {
    let node = builder.node(
        kind,
        Some(output),
        &[(input, PortCapacity::Single)],
        properties,
    );
    builder.connect(source, &node, input, None);
    node
}
