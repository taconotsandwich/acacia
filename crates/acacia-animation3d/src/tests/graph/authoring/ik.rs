//! The chain-IK pole and the full-body IK axis limits as authored: they reach
//! the compiled graph, an invalid limit names its field, and an authored limit
//! still constrains the solve once the graph has been through its binary.

use acacia_core::Entity;
use acacia_graph::{GraphElementId, GraphValue, PortCapacity, VariableId};
use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use crate::graph::descriptor::{AnimationNodeDescriptor, AnimationParameterId, compile_descriptor};
use crate::graph::eval::{EvalContext, evaluate};
use crate::graph::node::AxisLimit;
use crate::graph::parameter::AnimationParameters;
use crate::pose::PoseArena;
use crate::skeleton::{BoneTransform, Skeleton};

use super::builders::*;
use super::nodes_basic::asset;

const ROOT: usize = 0;
const TARGET: [f64; 3] = [1.2, 1.4, 0.0];

#[test]
fn chain_pole_and_axis_limits_reach_the_compiled_graph() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let target = vec3_variable(&mut builder, "target", TARGET);
    let rotation = vec3_variable(&mut builder, "rotation", [0.0; 3]);
    let pole = vec3_variable(&mut builder, "pole", [0.0, 1.0, 2.0]);
    let weight = builder.variable("weight", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    let rest = rest_pose(&mut builder);
    let chain = builder.node(
        Keys::NODE_IK_CHAIN,
        Some(Keys::PORT_IK_CHAIN_POSE),
        &[(Keys::PORT_IK_CHAIN_INPUT, PortCapacity::Single)],
        props([
            (
                Keys::PROPERTY_BONE_CHAIN,
                list(vec![
                    GraphValue::U64(0),
                    GraphValue::U64(1),
                    GraphValue::U64(2),
                ]),
            ),
            (Keys::PROPERTY_TARGET_PARAM, variable_value(target)),
            (Keys::PROPERTY_POLE_PARAM, variable_value(pole)),
            (Keys::PROPERTY_BLEND_WEIGHT, variable_value(weight)),
        ]),
    );
    builder.connect(&rest, &chain, Keys::PORT_IK_CHAIN_INPUT, None);
    let setting = root_setting(vec![
        ("x_limit", limit("free")),
        ("y_limit", limit("locked")),
        ("z_limit", limited(-30.0, 45.0)),
    ]);
    let solve = full_body_ik(&mut builder, &chain, target, rotation, setting);
    builder.output(&solve);

    let nodes = compile_decode(&builder.graph).nodes;

    let AnimationNodeDescriptor::IKChain { config, .. } = &nodes[1] else {
        panic!("{:?}", nodes[1]);
    };
    assert_eq!(config.pole_parameter, Some(AnimationParameterId(3)));
    assert_eq!(config.soft_reach, 0.0);
    let AnimationNodeDescriptor::FullBodyIK { bone_settings, .. } = &nodes[2] else {
        panic!("{:?}", nodes[2]);
    };
    let setting = &bone_settings[0];
    assert_eq!(
        [setting.x_limit, setting.y_limit, setting.z_limit],
        [
            AxisLimit::Free,
            AxisLimit::Locked,
            AxisLimit::Limited {
                min: -30.0,
                max: 45.0,
            },
        ]
    );
}

#[test]
fn invalid_axis_limits_name_their_bone_setting_field() {
    let path = format!("{}[0].z_limit", Keys::PROPERTY_BONE_SETTINGS);
    let missing_max = map([
        ("kind", GraphValue::String("limited".to_string())),
        ("min", GraphValue::F64(0.0)),
    ]);
    for (value, reason) in [
        (limited(10.0, -10.0), "min 10 is greater than max -10"),
        (limited(0.0, 1e39), "float is outside f32 range"),
        (missing_max, "missing required field 'max'"),
        (limit("bent"), "unknown axis limit kind 'bent'"),
        (GraphValue::String("locked".to_string()), "expected a map"),
    ] {
        let (builder, solve) = full_body_ik_graph(vec![("z_limit", value)]);

        let failure = compile(&builder.graph).expect_err(reason);

        let diagnostic = &failure.diagnostics.as_slice()[0];
        assert_eq!(diagnostic.code, "animation3d.property_invalid", "{reason}");
        assert_eq!(diagnostic.element, Some(GraphElementId::Node(solve.id)));
        assert_eq!(
            diagnostic.property,
            Some(reference(Keys::PROPERTY_BONE_SETTINGS))
        );
        assert!(
            diagnostic.message.contains(&path) && diagnostic.message.contains(reason),
            "{}",
            diagnostic.message
        );
    }
}

#[test]
fn authored_axis_limits_constrain_the_solve_after_the_binary_round_trip() {
    // Free, the pinned root turns about Z until the hand points at the target.
    let toward_target = -(TARGET[0] as f32).atan2(TARGET[1] as f32).to_degrees();
    let free = solved_root_degrees(Vec::new());
    assert!((free.z - toward_target).abs() < 1e-3, "{free}");

    let locked = solved_root_degrees(vec![("z_limit", limit("locked"))]);
    assert!(locked.abs_diff_eq(Vec3::ZERO, 1e-4), "{locked}");

    let limited = solved_root_degrees(vec![("z_limit", limited(-25.0, 45.0))]);
    assert!((limited.z + 25.0).abs() < 1e-3, "{limited}");
}

/// A full-body IK node with a pinned root that pulls the hand of [`skeleton`]
/// toward `target`, with one bone `setting`.
fn full_body_ik(
    builder: &mut GraphBuilder,
    input: &NodeHandle,
    target: VariableId,
    rotation: VariableId,
    setting: GraphValue,
) -> NodeHandle {
    let effector = map([
        ("bone_index", GraphValue::U64(2)),
        ("target_position_param", variable_value(target)),
        ("target_rotation_param", variable_value(rotation)),
        ("position_alpha", GraphValue::F64(1.0)),
        ("rotation_alpha", GraphValue::F64(0.0)),
        ("strength", GraphValue::F64(1.0)),
        ("chain_depth", GraphValue::U64(2)),
    ]);
    let node = builder.node(
        Keys::NODE_FULL_BODY_IK,
        Some(Keys::PORT_FULL_BODY_IK_POSE),
        &[(Keys::PORT_FULL_BODY_IK_INPUT, PortCapacity::Single)],
        props([
            (Keys::PROPERTY_EFFECTORS, list(vec![effector])),
            (Keys::PROPERTY_BONE_SETTINGS, list(vec![setting])),
            (Keys::PROPERTY_ITERATIONS, GraphValue::U64(20)),
            (Keys::PROPERTY_MAX_ANGLE, GraphValue::F64(180.0)),
            (
                Keys::PROPERTY_ROOT_BEHAVIOR,
                GraphValue::String("Pinned".to_string()),
            ),
        ]),
    );
    builder.connect(input, &node, Keys::PORT_FULL_BODY_IK_INPUT, None);
    node
}

/// A rest pose through [`full_body_ik`] to the output; `limits` are extra
/// fields of the root's bone setting.
fn full_body_ik_graph(limits: Vec<(&str, GraphValue)>) -> (GraphBuilder, NodeHandle) {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let target = vec3_variable(&mut builder, "target", TARGET);
    let rotation = vec3_variable(&mut builder, "rotation", [0.0; 3]);
    let rest = rest_pose(&mut builder);
    let solve = full_body_ik(&mut builder, &rest, target, rotation, root_setting(limits));
    builder.output(&solve);
    (builder, solve)
}

/// Compiles the graph to its binary, decodes that and compiles it for the
/// runtime, and evaluates it once; returns the root's local rotation as XYZ
/// Euler angles in degrees, the decomposition the solver limits.
fn solved_root_degrees(limits: Vec<(&str, GraphValue)>) -> Vec3 {
    let (builder, _) = full_body_ik_graph(limits);
    let graph = compile_descriptor(&compile_decode(&builder.graph)).expect("compile for runtime");
    let skeleton = skeleton();
    let context = EvalContext {
        sampling: Default::default(),
        delta_time: 1.0 / 60.0,
        skeleton: &skeleton,
        asset_server: None,
        physics_world: None,
        entity_global: None,
        active_montages: None,
        motion_match_lod_config: None,
        motion_match_lod_level: 0,
        motion_match_async_queries: None,
        entity: Entity::new(0, 1),
        frames_elapsed: 1,
    };
    let params = AnimationParameters::new(&graph.parameter_layout);
    let mut arena = PoseArena::new(graph.max_concurrent_poses, skeleton.bone_count);
    let mut state = vec![0; graph.state_size as usize];

    let output = evaluate(&graph.nodes, &mut state, &params, &mut arena, &context)
        .expect("the graph has an output");

    let (x, y, z) = arena.slot(output).transforms[ROOT]
        .rotation
        .to_euler(EulerRot::XYZ);
    Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees())
}

/// Root, spine and hand, one unit apart along +Y.
fn skeleton() -> Skeleton {
    let bone = |y: f32| BoneTransform {
        translation: Vec3::new(0.0, y, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    Skeleton::new(
        vec!["Root".into(), "Spine".into(), "Hand".into()],
        vec![-1, 0, 1],
        vec![bone(0.0), bone(1.0), bone(1.0)],
        vec![Mat4::IDENTITY; 3],
    )
}

fn root_setting(limits: Vec<(&str, GraphValue)>) -> GraphValue {
    let mut setting = map([
        ("bone_index", GraphValue::U64(ROOT as u64)),
        ("rotation_stiffness", GraphValue::F64(0.0)),
        ("position_stiffness", GraphValue::F64(0.0)),
        ("preferred_angles", GraphValue::Vec3([0.0; 3])),
        ("use_preferred_angles", GraphValue::Bool(false)),
    ]);
    let GraphValue::Map(fields) = &mut setting else {
        unreachable!();
    };
    fields.values.extend(
        limits
            .into_iter()
            .map(|(field, value)| (field.to_string(), value)),
    );
    setting
}

fn limit(kind: &str) -> GraphValue {
    map([("kind", GraphValue::String(kind.to_string()))])
}

fn limited(min: f64, max: f64) -> GraphValue {
    map([
        ("kind", GraphValue::String("limited".to_string())),
        ("min", GraphValue::F64(min)),
        ("max", GraphValue::F64(max)),
    ])
}

fn vec3_variable(builder: &mut GraphBuilder, name: &str, value: [f64; 3]) -> VariableId {
    builder.variable(name, Keys::TYPE_VEC3, Some(GraphValue::Vec3(value)))
}

fn rest_pose(builder: &mut GraphBuilder) -> NodeHandle {
    builder.node(
        Keys::NODE_REST_POSE,
        Some(Keys::PORT_REST_POSE_POSE),
        &[],
        props([]),
    )
}
