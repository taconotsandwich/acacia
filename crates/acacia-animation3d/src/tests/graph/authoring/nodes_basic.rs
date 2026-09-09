use acacia_core::AssetId;
use acacia_graph::{GraphValue, PortCapacity};

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use crate::graph::descriptor::{
    AnimationBlendSpace1DEntry, AnimationBlendSpace2DEntry, AnimationNodeDescriptor,
    AnimationNodeId, AnimationParameterId, AnimationSlotId,
};
use crate::pose::BoneMask;

use super::builders::*;

#[test]
fn rest_pose_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let rest_pose = builder.node(
        Keys::NODE_REST_POSE,
        Some(Keys::PORT_REST_POSE_POSE),
        &[],
        props([]),
    );
    builder.output(&rest_pose);

    assert_eq!(
        compile_decode(&builder.graph).nodes,
        vec![AnimationNodeDescriptor::RestPose {
            id: AnimationNodeId(1),
        }]
    );
}

#[test]
fn play_clip_round_trips() {
    let skeleton = asset("skeleton");
    let clip = asset("clip");
    let mut builder = GraphBuilder::new(skeleton);
    let speed = builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.25)));
    let play = play_clip(&mut builder, clip, Some(speed));
    builder.output(&play);

    let decoded = compile_decode(&builder.graph);
    assert_eq!(
        decoded.nodes,
        vec![AnimationNodeDescriptor::Clip {
            id: AnimationNodeId(1),
            clip: (clip).into(),
            speed_parameter: Some(AnimationParameterId(1)),
        }]
    );
}

#[test]
fn blend_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let alpha = builder.variable("alpha", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.4)));
    let a = play_clip(&mut builder, asset("a"), None);
    let b = play_clip(&mut builder, asset("b"), None);
    let blend = builder.node(
        Keys::NODE_BLEND,
        Some(Keys::PORT_BLEND_POSE),
        &[
            (Keys::PORT_BLEND_A, PortCapacity::Single),
            (Keys::PORT_BLEND_B, PortCapacity::Single),
        ],
        props([(Keys::PROPERTY_ALPHA_PARAM, variable_value(alpha))]),
    );
    builder.connect(&a, &blend, Keys::PORT_BLEND_A, None);
    builder.connect(&b, &blend, Keys::PORT_BLEND_B, None);
    builder.output(&blend);

    assert_eq!(
        compile_decode(&builder.graph).nodes[2],
        AnimationNodeDescriptor::Blend {
            id: AnimationNodeId(3),
            a: AnimationNodeId(1),
            b: AnimationNodeId(2),
            alpha_parameter: AnimationParameterId(1),
        }
    );
}

#[test]
fn blend_space_1d_round_trips() {
    let clip = asset("blend-1d");
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let parameter = builder.variable("axis", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.0)));
    let node = builder.node(
        Keys::NODE_BLEND_SPACE_1D,
        Some(Keys::PORT_BLEND_SPACE_1D_POSE),
        &[],
        props([
            (Keys::PROPERTY_PARAM, variable_value(parameter)),
            (
                Keys::PROPERTY_ENTRIES,
                list(vec![map([
                    ("position", GraphValue::F64(-0.75)),
                    ("clip", asset_value(clip)),
                ])]),
            ),
        ]),
    );
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[0],
        AnimationNodeDescriptor::BlendSpace1D {
            id: AnimationNodeId(1),
            parameter: AnimationParameterId(1),
            entries: vec![AnimationBlendSpace1DEntry {
                position: -0.75,
                clip: (clip).into(),
            }],
        }
    );
}

#[test]
fn blend_space_2d_round_trips() {
    let clip = asset("blend-2d");
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let x = builder.variable("x", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.0)));
    let y = builder.variable("y", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.0)));
    let node = builder.node(
        Keys::NODE_BLEND_SPACE_2D,
        Some(Keys::PORT_BLEND_SPACE_2D_POSE),
        &[],
        props([
            (Keys::PROPERTY_PARAM_X, variable_value(x)),
            (Keys::PROPERTY_PARAM_Y, variable_value(y)),
            (
                Keys::PROPERTY_ENTRIES,
                list(vec![map([
                    ("position", GraphValue::Vec2([0.25, -0.5])),
                    ("clip", asset_value(clip)),
                ])]),
            ),
        ]),
    );
    builder.output(&node);

    assert_eq!(
        compile_decode(&builder.graph).nodes[0],
        AnimationNodeDescriptor::BlendSpace2D {
            id: AnimationNodeId(1),
            x_parameter: AnimationParameterId(1),
            y_parameter: AnimationParameterId(2),
            entries: vec![AnimationBlendSpace2DEntry {
                position: [0.25, -0.5],
                clip: (clip).into(),
            }],
        }
    );
}

#[test]
fn additive_blend_round_trips() {
    assert_two_input_blend(
        Keys::NODE_ADDITIVE_BLEND,
        Keys::PORT_ADDITIVE_BLEND_POSE,
        Keys::PORT_ADDITIVE_BLEND_BASE,
        Keys::PORT_ADDITIVE_BLEND_ADDITIVE,
        |id, a, b, alpha| AnimationNodeDescriptor::AdditiveBlend {
            id,
            base: a,
            additive: b,
            alpha_parameter: alpha,
        },
    );
}

#[test]
fn layer_blend_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let alpha = builder.variable("alpha", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.5)));
    let base = play_clip(&mut builder, asset("base"), None);
    let overlay = play_clip(&mut builder, asset("overlay"), None);
    let layer = builder.node(
        Keys::NODE_LAYER_BLEND,
        Some(Keys::PORT_LAYER_BLEND_POSE),
        &[
            (Keys::PORT_LAYER_BLEND_BASE, PortCapacity::Single),
            (Keys::PORT_LAYER_BLEND_OVERLAY, PortCapacity::Single),
        ],
        props([
            (Keys::PROPERTY_ALPHA_PARAM, variable_value(alpha)),
            (
                Keys::PROPERTY_MASK_WEIGHTS,
                list(vec![GraphValue::F64(0.25), GraphValue::F64(1.0)]),
            ),
        ]),
    );
    builder.connect(&base, &layer, Keys::PORT_LAYER_BLEND_BASE, None);
    builder.connect(&overlay, &layer, Keys::PORT_LAYER_BLEND_OVERLAY, None);
    builder.output(&layer);

    assert_eq!(
        compile_decode(&builder.graph).nodes[2],
        AnimationNodeDescriptor::LayerBlend {
            id: AnimationNodeId(3),
            base: AnimationNodeId(1),
            overlay: AnimationNodeId(2),
            mask: Some(BoneMask {
                weights: vec![0.25, 1.0],
            }),
            alpha_parameter: AnimationParameterId(1),
        }
    );
}

#[test]
fn select_round_trips() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let condition = builder.variable("branch", Keys::TYPE_INT, Some(GraphValue::I64(0)));
    let a = play_clip(&mut builder, asset("a"), None);
    let b = play_clip(&mut builder, asset("b"), None);
    let select = builder.node(
        Keys::NODE_SELECT,
        Some(Keys::PORT_SELECT_POSE),
        &[(Keys::PORT_SELECT_BRANCHES, PortCapacity::Multi)],
        props([(Keys::PROPERTY_CONDITION_PARAM, variable_value(condition))]),
    );
    builder.connect(&b, &select, Keys::PORT_SELECT_BRANCHES, Some(1));
    builder.connect(&a, &select, Keys::PORT_SELECT_BRANCHES, Some(0));
    builder.output(&select);

    assert_eq!(
        compile_decode(&builder.graph).nodes[2],
        AnimationNodeDescriptor::Select {
            id: AnimationNodeId(3),
            condition_parameter: AnimationParameterId(1),
            branches: vec![AnimationNodeId(1), AnimationNodeId(2)],
        }
    );
}

#[test]
fn mirror_round_trips() {
    let mirror_map = asset("mirror-map");
    assert_single_input(
        Keys::NODE_MIRROR,
        Keys::PORT_MIRROR_POSE,
        Keys::PORT_MIRROR_INPUT,
        props([(Keys::PROPERTY_MIRROR_MAP, asset_value(mirror_map))]),
        |id, input| AnimationNodeDescriptor::Mirror {
            id,
            input,
            mirror_map_id: mirror_map,
        },
    );
}

#[test]
fn inertialize_round_trips() {
    assert_single_input(
        Keys::NODE_INERTIALIZE,
        Keys::PORT_INERTIALIZE_POSE,
        Keys::PORT_INERTIALIZE_INPUT,
        props([(Keys::PROPERTY_DURATION, GraphValue::F64(0.35))]),
        |id, input| AnimationNodeDescriptor::Inertialize {
            id,
            input,
            duration: 0.35,
        },
    );
}

#[test]
fn montage_slot_round_trips_and_declares_slot() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let source = play_clip(&mut builder, asset("clip"), None);
    let slot = builder.node(
        Keys::NODE_MONTAGE_SLOT,
        Some(Keys::PORT_MONTAGE_SLOT_POSE),
        &[(Keys::PORT_MONTAGE_SLOT_SOURCE, PortCapacity::Single)],
        props([(
            Keys::PROPERTY_SLOT_NAME,
            GraphValue::String("UpperBody".to_string()),
        )]),
    );
    builder.connect(&source, &slot, Keys::PORT_MONTAGE_SLOT_SOURCE, None);
    builder.output(&slot);

    let decoded = compile_decode(&builder.graph);
    assert_eq!(decoded.slots[0].id, AnimationSlotId(1));
    assert_eq!(decoded.slots[0].name, "UpperBody");
    assert_eq!(
        decoded.nodes[1],
        AnimationNodeDescriptor::MontageSlot {
            id: AnimationNodeId(2),
            slot: AnimationSlotId(1),
            source: AnimationNodeId(1),
            mask: None,
        }
    );
}

#[test]
fn output_node_routes_its_pose_source() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let source = play_clip(&mut builder, asset("clip"), None);
    builder.output(&source);
    assert_eq!(compile_decode(&builder.graph).output, AnimationNodeId(1));
}

pub(super) fn play_clip(
    builder: &mut GraphBuilder,
    clip: AssetId,
    speed: Option<acacia_graph::VariableId>,
) -> NodeHandle {
    let mut properties = props([(Keys::PROPERTY_CLIP, asset_value(clip))]);
    if let Some(speed) = speed {
        properties.insert(key(Keys::PROPERTY_SPEED_PARAM), variable_value(speed));
    }
    builder.node(
        Keys::NODE_PLAY_CLIP,
        Some(Keys::PORT_PLAY_CLIP_POSE),
        &[],
        properties,
    )
}

pub(super) fn asset(name: &str) -> AssetId {
    AssetId::from_stable_name(&format!("test://animation-authoring/{name}"))
}

fn assert_two_input_blend(
    kind: &str,
    output: &str,
    input_a: &str,
    input_b: &str,
    expected: impl FnOnce(
        AnimationNodeId,
        AnimationNodeId,
        AnimationNodeId,
        AnimationParameterId,
    ) -> AnimationNodeDescriptor,
) {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let alpha = builder.variable("alpha", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.5)));
    let a = play_clip(&mut builder, asset("a"), None);
    let b = play_clip(&mut builder, asset("b"), None);
    let blend = builder.node(
        kind,
        Some(output),
        &[
            (input_a, PortCapacity::Single),
            (input_b, PortCapacity::Single),
        ],
        props([(Keys::PROPERTY_ALPHA_PARAM, variable_value(alpha))]),
    );
    builder.connect(&a, &blend, input_a, None);
    builder.connect(&b, &blend, input_b, None);
    builder.output(&blend);
    assert_eq!(
        compile_decode(&builder.graph).nodes[2],
        expected(
            AnimationNodeId(3),
            AnimationNodeId(1),
            AnimationNodeId(2),
            AnimationParameterId(1),
        )
    );
}

fn assert_single_input(
    kind: &str,
    output: &str,
    input: &str,
    properties: acacia_graph::PropertyMap,
    expected: impl FnOnce(AnimationNodeId, AnimationNodeId) -> AnimationNodeDescriptor,
) {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let source = play_clip(&mut builder, asset("clip"), None);
    let node = builder.node(
        kind,
        Some(output),
        &[(input, PortCapacity::Single)],
        properties,
    );
    builder.connect(&source, &node, input, None);
    builder.output(&node);
    assert_eq!(
        compile_decode(&builder.graph).nodes[1],
        expected(AnimationNodeId(2), AnimationNodeId(1))
    );
}
